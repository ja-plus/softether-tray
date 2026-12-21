//! Immediate-mode views for every page, the sidebar and dialogs.

mod client;
mod diag;
mod modals;
mod nic;
mod overview;
mod profiles;
mod routes;
mod settings;

use cpui::{IconName, Style, Ui};
use std::sync::LazyLock;

use crate::desktop::ops;
use softether_tray_lib::client_dir::ClientSource;

use super::app::{AutoState, Modal, Page, ToastTone, TrayApp};
use super::strings::t;
use super::widgets;

static APP_ICON: LazyLock<cpui::Bitmap> = LazyLock::new(super::theme::app_icon_bitmap);

impl TrayApp {
    pub fn render_sidebar(&mut self, ui: &mut Ui<'_>) {
        let theme_now = ui.theme();
        let (width, height) = ui.window_size();
        let compact = width < 700.0;
        let short = height < 470.0;
        let connected = self.overview.as_ref().is_some_and(|o| o.snapshot.is_some());
        let mut next_page: Option<Page> = None;
        let entries = [
            (Page::Overview, IconName::Plug, t("app.nav.connections")),
            (Page::Profiles, IconName::Layers, t("app.nav.profiles")),
            (Page::Diag, IconName::Timer, t("app.nav.diag")),
            (Page::Client, IconName::Package, t("app.nav.client")),
            (Page::Nic, IconName::Server, t("app.nav.nic")),
            (Page::Routes, IconName::Diagram, t("app.nav.routes")),
        ];

        let quit_clicked = ui
            .container(
                Style::column()
                    .w(if compact { 60 } else { 200 })
                    .h_fill()
                    .p(if compact || short { 8 } else { 12 })
                    .gap(if short { 1 } else { 4 })
                    .bg(theme_now.surface),
            )
            .children(|ui| {
                if !short || !compact {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .gap(10)
                        .px(6)
                        .py(if short { 2 } else { 10 })
                        .children(|ui| {
                            ui.image(&APP_ICON).size(32, 32).alt("SoftEther Tray");
                            if !compact {
                                ui.column().children(|ui| {
                                    ui.text("SoftEther Tray").font_semibold();
                                    ui.text(format!("v{}", self.version)).text_sm().muted();
                                });
                            }
                        });
                }
                for (page, icon, label) in entries {
                    if page == Page::Client && !short {
                        ui.column().w_fill().p(8).children(|ui| ui.separator());
                    }
                    let status = (page == Page::Overview).then_some(connected);
                    if widgets::nav_button(ui, icon, label, self.page == page, compact, status) {
                        next_page = Some(page);
                    }
                }
                ui.spacer();
                ui.separator();
                if widgets::nav_button(
                    ui,
                    IconName::Settings,
                    t("app.nav.settings"),
                    self.page == Page::Settings,
                    compact,
                    None,
                ) {
                    next_page = Some(Page::Settings);
                }
                widgets::nav_button(ui, IconName::LogOut, t("app.quit"), false, compact, None)
            });
        let border = ui.theme().border;
        ui.container(Style::row().w(1).h_fill().bg(border))
            .children(|_| {});

        if let Some(page) = next_page {
            if page != self.page {
                self.page = page;
                self.on_page_enter(page);
            }
        }
        if quit_clicked {
            self.open_modal(Modal::QuitConfirm);
        }
    }

    pub fn render_page(&mut self, ui: &mut Ui<'_>) {
        let narrow = ui.window_size().0 < 800.0;
        ui.scroll().fill().items_center().children(|ui| {
            ui.column()
                .w_fill()
                .max_w(1040)
                .px(if narrow { 14 } else { 24 })
                .py(if narrow { 12 } else { 20 })
                .gap(14)
                .children(|ui| match self.page {
                    Page::Overview => self.page_overview(ui),
                    Page::Profiles => self.page_profiles(ui),
                    Page::Diag => self.page_diag(ui),
                    Page::Client => self.page_client(ui),
                    Page::Nic => self.page_nic(ui),
                    Page::Routes => self.page_routes(ui),
                    Page::Settings => self.page_settings(ui),
                });
        });
    }

    pub fn drain_toasts(&mut self, ui: &mut Ui<'_>) {
        let toasts: Vec<_> = self.pending_toasts.drain(..).collect();
        for toast in toasts {
            let view = ui.toast(&toast.text);
            match toast.tone {
                ToastTone::Success => {
                    view.success();
                }
                ToastTone::Danger => {
                    view.danger();
                }
            }
        }
    }

    /// The auto-save status line shared by settings-like pages.
    pub(super) fn auto_status_bar(&mut self, ui: &mut Ui<'_>, idle_key: Option<&'static str>) {
        if idle_key.is_none() && self.auto_state == AutoState::Idle {
            return;
        }
        let theme_now = ui.theme();
        let text = self.auto_text_for(idle_key);
        let state = self.auto_state;
        let error = state == AutoState::Error;
        ui.row()
            .w_fill()
            .items_center()
            .gap(8)
            .pt(4)
            .children(|ui| {
                let color = match state {
                    AutoState::Saving => theme_now.muted_foreground,
                    AutoState::Saved => theme_now.success,
                    AutoState::Blocked => theme_now.warning,
                    AutoState::Error => theme_now.danger,
                    AutoState::Idle => theme_now.muted_foreground,
                };
                ui.container(Style::row().size(6, 6).rounded(3).bg(color))
                    .children(|_| {});
                ui.text(&text).text_sm().text_color(color).w_fill();
                if error && ui.button(t("settings.retrySave")).ghost().small().clicked() {
                    self.attempt_autosave(true);
                }
            });
    }

    pub fn edit_client_source_bundled(&mut self, bundled_dir: Option<&str>) {
        let dir = bundled_dir
            .unwrap_or(client_dir_bundled_fallback())
            .to_owned();
        let running = self
            .overview
            .as_ref()
            .map(|o| o.service_running)
            .unwrap_or(false);
        let running_dir = self.overview.as_ref().and_then(|o| o.running_dir.clone());
        if running && running_dir.as_deref() != Some(dir.as_str()) {
            self.open_modal(Modal::SwitchClient {
                dir,
                source: "bundled".into(),
                connect_name: None,
            });
        } else {
            self.edit_settings(|settings| {
                ops::apply_client_choice(settings, &dir, Some("bundled"));
            });
        }
    }

    pub fn pick_detected_dir(&mut self, dir: &str, source: &str) {
        let dir = dir.trim();
        if dir.is_empty() {
            return;
        }
        let running = self
            .overview
            .as_ref()
            .map(|o| o.service_running)
            .unwrap_or(false);
        let running_dir = self.overview.as_ref().and_then(|o| o.running_dir.clone());
        if running && running_dir.as_deref() != Some(dir) {
            self.open_modal(Modal::SwitchClient {
                dir: dir.to_owned(),
                source: source.to_owned(),
                connect_name: None,
            });
        } else {
            let dir = dir.to_owned();
            let source = source.to_owned();
            self.edit_settings(|settings| {
                let parsed = ClientSource::parse(&source);
                ops::apply_client_choice(settings, &dir, parsed.map(ClientSource::as_str));
            });
        }
    }
}

fn client_dir_bundled_fallback() -> &'static str {
    softether_tray_lib::client_dir::BUNDLED_CLIENT_DIR
}
