use cpui::{Color, IconName, Rect, Sizing, Style, Ui};

use crate::desktop::app::TrayApp;
use crate::desktop::strings::{fmt, t};
use crate::desktop::theme;
use crate::desktop::widgets;

impl TrayApp {
    pub(super) fn page_settings(&mut self, ui: &mut Ui<'_>) {
        let mut picked_locale: Option<String> = None;
        let mut picked_style: Option<String> = None;
        let mut picked_account = self.settings.active_account.clone();
        let mut account_changed = false;
        let mut flags_changed = false;
        let mut autostart = self.autostart;
        let mut autostart_changed = false;
        let mut diag_changed = false;
        let mut change_auto_connect = false;
        let mut change_minimize = false;
        let mut change_notifications = false;
        let mut change_start_client = false;
        let mut change_stop_client = false;

        widgets::page_header(ui, t("settings.title"), |_ui| {});
        widgets::subtitle(
            ui,
            fmt("settings.subtitle", &[("dir", &self.config_dir)]),
        );

        // Language.
        let current_locale = self.settings.locale.clone();
        widgets::card(ui).children(|ui| {
            ui.text(t("settings.language")).font_medium();
            ui.flow().gap(8).children(|ui| {
                for (value, label) in [
                    ("zh", t("settings.languageZh")),
                    ("en", t("settings.languageEn")),
                ] {
                    let selected = current_locale == value;
                    let clicked = widgets::selectable_card(ui, selected, |ui| {
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.container(
                                Style::row()
                                    .size(14, 14)
                                    .rounded(7)
                                    .border(
                                        1.5,
                                        if selected {
                                            ui.theme().accent
                                        } else {
                                            ui.theme().border_strong
                                        },
                                    )
                                    .items_center()
                                    .justify_center()
                                    .bg(if selected {
                                        ui.theme().accent
                                    } else {
                                        ui.theme().surface
                                    }),
                            )
                            .children(|ui| {
                                if selected {
                                    let ink = ui.theme().accent_foreground;
                                    ui.icon(IconName::Check).size(10).text_color(ink);
                                }
                            });
                            ui.text(label);
                        });
                    });
                    if clicked {
                        picked_locale = Some(value.to_owned());
                    }
                }
            });
        });

        // Style.
        let current_style = theme::normalize_style(&self.settings.ui_style);
        widgets::card(ui).children(|ui| {
            ui.text(t("settings.style")).font_medium();
            let options: [(&str, &str, &str); 3] = [
                ("win11", t("settings.style1"), t("settings.style1Desc")),
                ("deepin", t("settings.style2"), t("settings.style2Desc")),
                ("mac", t("settings.style3"), t("settings.style3Desc")),
            ];
            ui.grid(200).gap(10).children(|ui| {
                for (value, name, desc) in options {
                    let selected = current_style == value;
                    let clicked = widgets::selectable_card(ui, selected, |ui| {
                        style_preview(ui, value, 64.0);
                        ui.text(name).font_medium();
                        ui.text(desc).text_sm().muted();
                    });
                    if clicked {
                        picked_style = Some(value.to_owned());
                    }
                }
            });
        });

        // Defaults and startup.
        let accounts = self
            .overview
            .as_ref()
            .map(|o| o.accounts.clone())
            .unwrap_or_default();
        let account_options: Vec<(Option<String>, String)> = std::iter::once((
            None,
            t("settings.noAccount").to_owned(),
        ))
        .chain(
            accounts
                .iter()
                .map(|a| (Some(a.name.clone()), a.name.clone())),
        )
        .collect();
        let mut truncated_account = picked_account
            .clone()
            .filter(|name| accounts.iter().any(|a| &a.name == name));
        widgets::card(ui).children(|ui| {
            ui.text(t("settings.defaults")).font_medium();
            ui.field(t("settings.activeAccount")).children(|ui| {
                if ui
                    .select(&mut truncated_account, &account_options)
                    .w(320)
                    .changed()
                {
                    picked_account = truncated_account.clone();
                    account_changed = true;
                }
            });
            ui.separator();
            ui.text(t("settings.startupSection")).font_medium();
            if widgets::switch_row(
                ui,
                t("settings.autoConnect"),
                None,
                &mut self.settings.routes.auto_connect,
            ) {
                change_auto_connect = true;
            }
            if widgets::switch_row(
                ui,
                t("settings.minimizeOnClose"),
                None,
                &mut self.settings.minimize_on_close,
            ) {
                change_minimize = true;
            }
            if widgets::switch_row(
                ui,
                t("settings.notifications"),
                None,
                &mut self.settings.notifications,
            ) {
                change_notifications = true;
            }
            if widgets::switch_row(
                ui,
                t("settings.autostart"),
                None,
                &mut autostart,
            ) {
                autostart_changed = true;
            }
            ui.separator();
            ui.text(t("settings.clientServiceSection")).font_medium();
            if widgets::switch_row(
                ui,
                t("settings.startClient"),
                None,
                &mut self.settings.start_client_on_launch,
            ) {
                change_start_client = true;
            }
            if widgets::switch_row(
                ui,
                t("settings.stopClient"),
                None,
                &mut self.settings.stop_client_on_exit,
            ) {
                change_stop_client = true;
            }
            ui.text(t("settings.clientHint")).text_sm().muted();
            if let Some(error) = self.autostart_error.clone() {
                ui.alert(error).danger();
            }
        });

        // Diagnostics default target.
        widgets::card(ui).children(|ui| {
            ui.text(t("client.diagTitle")).font_medium();
            ui.field(t("client.diagTargetLabel")).children(|ui| {
                if ui
                    .text_input(&mut self.settings.diag_target)
                    .placeholder(t("diag.targetPlaceholder"))
                    .w(360)
                    .changed()
                {
                    diag_changed = true;
                }
            });
            ui.text(t("client.diagHint")).text_sm().muted();
        });

        self.auto_status_bar(ui, "settings.autoSaveHint");

        if let Some(locale) = picked_locale {
            if locale != self.settings.locale {
                softether_tray_lib::i18n::set_locale(&locale);
                self.edit_settings(|settings| {
                    settings.locale = locale.clone();
                });
            }
        }
        if let Some(style) = picked_style {
            if style != self.settings.ui_style {
                self.edit_settings(|settings| {
                    settings.ui_style = style.clone();
                });
            }
        }
        if account_changed {
            self.edit_settings(|settings| {
                settings.active_account = picked_account.clone();
            });
        }
        if change_auto_connect
            || change_minimize
            || change_notifications
            || change_start_client
            || change_stop_client
            || diag_changed
        {
            flags_changed = true;
        }
        if flags_changed {
            self.mark_settings_dirty();
        }
        if autostart_changed {
            self.autostart = autostart;
            self.request_autostart(autostart);
        }
    }
}

fn style_preview(ui: &mut Ui<'_>, style: &str, height: f32) {
    let style = style.to_owned();
    ui.canvas(Sizing::FILL, height)
        .rounded(6.0)
        .pointer_events_none()
        .paint(move |p| {
            let (w, h) = p.size();
            let (bg, side, nav, nav_on, card, button) = match style.as_str() {
                "deepin" => (
                    Color::hex(0xeef1f6),
                    Color::hex(0xf8fafd),
                    Color::hex(0xdde3ec),
                    Color::hex(0x2b79ff),
                    Color::hex(0xffffff),
                    Color::hex(0x2b79ff),
                ),
                "mac" => (
                    Color::hex(0xf5f5f7),
                    Color::hex(0xeceef1),
                    Color::hex(0xdfdfe4),
                    Color::hex(0x007aff),
                    Color::hex(0xffffff),
                    Color::hex(0x007aff),
                ),
                _ => (
                    Color::hex(0xf3f3f3),
                    Color::hex(0xffffff),
                    Color::hex(0xe5e5e5),
                    Color::hex(0x0067c0),
                    Color::hex(0xffffff),
                    Color::hex(0x0067c0),
                ),
            };
            p.rect(Rect::new(0.0, 0.0, w, h), bg);
            let side_w = w * 0.34;
            p.rect(Rect::new(0.0, 0.0, side_w, h), side);
            p.line((side_w, 0.0), (side_w, h), 1.0, nav);
            if style == "mac" {
                p.circle((8.0, 8.0), 2.5, 2.5, Color::hex(0xff5f57));
                p.circle((16.0, 8.0), 2.5, 2.5, Color::hex(0xfebc2e));
                p.circle((24.0, 8.0), 2.5, 2.5, Color::hex(0x28c840));
            }
            let top = if style == "mac" { 17.0 } else { 12.0 };
            for i in 0..3 {
                let y = top + i as f32 * (h - top) / 4.0;
                let color = if i == 0 { nav_on } else { nav };
                let height = if i == 0 { 6.0 } else { 5.0 };
                let radius = if style == "win11" { 2.0 } else { height / 2.0 };
                p.rounded(
                    Rect::new(6.0, y, (side_w - 12.0).max(2.0), height),
                    radius,
                    color,
                );
            }
            p.rounded(
                Rect::new(side_w + 8.0, 10.0, (w - side_w - 16.0).max(2.0), 22.0),
                5.0,
                card,
            );
            p.rounded(
                Rect::new(side_w + 8.0, 38.0, 34.0, 11.0),
                4.0,
                button,
            );
        });
}
