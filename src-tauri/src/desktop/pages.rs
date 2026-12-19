//! Immediate-mode views for every page, the title bar, sidebar and dialogs.

mod client;
mod diag;
mod modals;
mod nic;
mod overview;
mod profiles;
mod routes;
mod settings;

use cpui::{Color, CursorIcon, IconName, Style, Tone, Ui};

use crate::desktop::ops;
use softether_tray_lib::client_dir::ClientSource;

use super::app::{AutoState, Modal, Page, ToastTone, TrayApp};
use super::strings::t;
use super::theme;
use super::widgets;

const SIDEBAR_WIDTH: f32 = 214.0;

impl TrayApp {
    pub fn render_titlebar(&mut self, ui: &mut Ui<'_>) {
        let style_name = theme::normalize_style(&self.settings.ui_style).to_owned();
        let theme_now = ui.theme();
        let bg = theme::titlebar_bg(&style_name, &theme_now);
        let maximized = ui.window_maximized();
        let mac = style_name == "mac";
        let status = match &self.overview {
            Some(overview) => {
                let state = if overview.snapshot.is_some() {
                    format!(
                        " · {} · {}",
                        overview
                            .snapshot
                            .as_ref()
                            .map(|s| s.name.as_str())
                            .unwrap_or(""),
                        t("status.connected")
                    )
                } else {
                    format!(" · {}", t("status.disconnected"))
                };
                format!("SoftEther Tray{state}")
            }
            None => "SoftEther Tray".to_owned(),
        };

        let titlebar_icon = theme::titlebar_icon();
        ui.row()
            .w_fill()
            .h(46)
            .px(16)
            .gap(10)
            .items_center()
            .bg(bg)
            .drag_window()
            .children(|ui| {
                if mac {
                    ui.row().gap(8).items_center().children(|ui| {
                        if widgets::caption_button(ui, IconName::Minus, false, &style_name) {
                            ui.minimize_window();
                        }
                        if widgets::caption_button(
                            ui,
                            if maximized {
                                IconName::WindowRestore
                            } else {
                                IconName::WindowMaximize
                            },
                            false,
                            &style_name,
                        ) {
                            ui.set_window_maximized(!maximized);
                        }
                        if widgets::caption_button(ui, IconName::Close, true, &style_name) {
                            ui.request_close();
                        }
                    });
                    ui.spacer();
                    ui.text(&status).text_sm().muted();
                    ui.spacer();
                } else {
                    ui.container(
                        Style::row()
                            .size(28, 28)
                            .rounded(8)
                            .bg(theme_now.accent)
                            .items_center()
                            .justify_center(),
                    )
                    .children(|ui| {
                        ui.image(&titlebar_icon)
                            .size(20, 20)
                            .alt("SoftEther Tray");
                    });
                    ui.text(&status).text_sm().font_medium().truncate();
                    ui.spacer();
                }
                if !mac {
                    ui.row().gap(2).items_center().children(|ui| {
                        if widgets::caption_button(ui, IconName::Minus, false, &style_name) {
                            ui.minimize_window();
                        }
                        if widgets::caption_button(
                            ui,
                            if maximized {
                                IconName::WindowRestore
                            } else {
                                IconName::WindowMaximize
                            },
                            false,
                            &style_name,
                        ) {
                            ui.set_window_maximized(!maximized);
                        }
                        if widgets::caption_button(ui, IconName::Close, true, &style_name) {
                            ui.request_close();
                        }
                    });
                }
            });
        let border = ui.theme().border;
        ui.container(Style::row().w_fill().h(1).bg(border))
            .children(|_| {});
    }

    pub fn render_sidebar(&mut self, ui: &mut Ui<'_>) {
        let style_name = theme::normalize_style(&self.settings.ui_style).to_owned();
        let theme_now = ui.theme();
        let bg = theme::sidebar_bg(&style_name, &theme_now);
        let connected = self
            .overview
            .as_ref()
            .map(|o| o.snapshot.is_some())
            .unwrap_or(false);
        let mut next_page: Option<Page> = None;
        let mut quit_clicked = false;
        let version = self.version.clone();
        let entries: [(Page, IconName, &'static str); 7] = [
            (Page::Overview, IconName::ListTree, t("app.nav.connections")),
            (Page::Profiles, IconName::Layers, t("app.nav.profiles")),
            (Page::Diag, IconName::Timer, t("app.nav.diag")),
            (Page::Client, IconName::Package, t("app.nav.client")),
            (Page::Nic, IconName::Server, t("app.nav.nic")),
            (Page::Routes, IconName::Diagram, t("app.nav.routes")),
            (Page::Settings, IconName::Settings, t("app.nav.settings")),
        ];

        ui.container(
            Style::column()
                .w(SIDEBAR_WIDTH)
                .h_fill()
                .p(12)
                .gap(4)
                .bg(bg),
        )
        .children(|ui| {
            for (page, icon, label) in entries {
                let active = self.page == page;
                if widgets::nav_button(ui, icon, label, active, &style_name, |ui| {
                    if page == Page::Overview {
                        let (text, tone) = if connected {
                            (t("app.badge.connected"), Tone::Success)
                        } else {
                            (t("app.badge.offline"), Tone::Neutral)
                        };
                        if active {
                            ui.container(
                                Style::row()
                                    .px(8)
                                    .py(2)
                                    .rounded(9999)
                                    .bg(Color::hex(0xffffff).alpha(0.22)),
                            )
                            .children(|ui| {
                                ui.text(text)
                                    .text_sm()
                                    .text_color(Color::hex(0xffffff));
                            });
                        } else {
                            ui.badge(text).tone(tone);
                        }
                    }
                }) {
                    next_page = Some(page);
                }
            }
            ui.spacer();
            ui.text(format!("SoftEther Tray v{version}"))
                .text_sm()
                .muted()
                .truncate();
            let quit_hover = theme_now.foreground.alpha(0.08);
            let (_, quit_response) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .items_center()
                        .gap(8)
                        .px(10)
                        .py(8)
                        .rounded(theme_now.radius)
                        .bg(Color::hex(0).alpha(0.0)),
                )
                .hover(move |style| style.bg(quit_hover))
                .children_with_response(|ui| {
                    ui.icon(IconName::LogOut)
                        .size(15)
                        .text_color(theme_now.foreground);
                    ui.text(t("app.quit")).text_color(theme_now.foreground);
                });
            if quit_response.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if quit_response.clicked() {
                quit_clicked = true;
            }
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
        ui.scroll().fill().children(|ui| {
            ui.column()
                .w_fill()
                .px(28)
                .py(24)
                .gap(16)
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
    pub(super) fn auto_status_bar(&mut self, ui: &mut Ui<'_>, idle_key: &'static str) {
        let theme_now = ui.theme();
        let text = self.auto_text_for(idle_key);
        let state = self.auto_state;
        let error = state == AutoState::Error;
        ui.row().w_fill().items_center().gap(8).pt(4).children(|ui| {
            let color = match state {
                AutoState::Saving => theme_now.muted_foreground,
                AutoState::Saved => theme_now.success,
                AutoState::Blocked => theme_now.warning,
                AutoState::Error => theme_now.danger,
                AutoState::Idle => theme_now.muted_foreground,
            };
            ui.container(
                Style::row()
                    .size(6, 6)
                    .rounded(3)
                    .bg(color),
            )
            .children(|_| {});
            ui.text(&text).text_sm().text_color(color);
            ui.spacer();
            if error && ui.button(t("settings.retrySave")).ghost().small().clicked() {
                self.attempt_autosave(true);
            }
        });
    }

    pub fn edit_client_source_bundled(&mut self, bundled_dir: Option<&str>) {
        let dir = bundled_dir.unwrap_or(client_dir_bundled_fallback()).to_owned();
        let running = self
            .overview
            .as_ref()
            .map(|o| o.service_running)
            .unwrap_or(false);
        let running_dir = self
            .overview
            .as_ref()
            .and_then(|o| o.running_dir.clone());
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
        let running_dir = self
            .overview
            .as_ref()
            .and_then(|o| o.running_dir.clone());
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
