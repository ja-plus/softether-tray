use cpui::{IconName, Style, Ui};

use crate::desktop::app::{appearance_from_setting, TrayApp};
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

fn choice_card(ui: &mut Ui<'_>, selected: bool, label: &str) -> bool {
    widgets::selectable_card(ui, selected, |ui| {
        ui.row().gap(8).items_center().children(|ui| {
            let theme = ui.theme();
            ui.container(
                Style::row()
                    .size(14, 14)
                    .rounded(7)
                    .border(
                        1.5,
                        if selected {
                            theme.accent
                        } else {
                            theme.border_strong
                        },
                    )
                    .items_center()
                    .justify_center()
                    .bg(if selected {
                        theme.accent
                    } else {
                        theme.surface
                    }),
            )
            .children(|ui| {
                if selected {
                    ui.icon(IconName::Check)
                        .size(10)
                        .text_color(theme.accent_foreground);
                }
            });
            ui.text(label);
        });
    })
}

impl TrayApp {
    pub(super) fn page_settings(&mut self, ui: &mut Ui<'_>) {
        let mut picked_locale: Option<String> = None;
        let mut picked_appearance: Option<String> = None;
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
        widgets::subtitle(ui, fmt("settings.subtitle", &[("dir", &self.config_dir)]));

        // Keep both sets of choices aligned when their labels fit beside them.
        widgets::card(ui).children(|ui| {
            let language = [
                ("zh", t("settings.languageZh")),
                ("en", t("settings.languageEn")),
            ];
            let appearance = [
                ("system", t("settings.appearanceSystem")),
                ("light", t("settings.appearanceLight")),
                ("dark", t("settings.appearanceDark")),
            ];
            let layout = if ui.available_width() >= 500.0 {
                Style::row().items_center().justify_between()
            } else {
                Style::column()
            };
            for (label, options, current, picked) in [
                (
                    t("settings.language"),
                    &language[..],
                    &self.settings.locale,
                    &mut picked_locale,
                ),
                (
                    t("settings.appearance"),
                    &appearance[..],
                    &self.settings.appearance,
                    &mut picked_appearance,
                ),
            ] {
                ui.container(layout.w_fill().gap(8)).children(|ui| {
                    ui.text(label).font_medium();
                    ui.flow().gap(8).children(|ui| {
                        for &(value, label) in options {
                            if choice_card(ui, current == value, label) {
                                *picked = Some(value.to_owned());
                            }
                        }
                    });
                });
            }
        });

        // Defaults and startup.
        let accounts = self
            .overview
            .as_ref()
            .map(|o| o.accounts.clone())
            .unwrap_or_default();
        let account_options: Vec<(Option<String>, String)> =
            std::iter::once((None, t("settings.noAccount").to_owned()))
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
                    .w_fill()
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
            if widgets::switch_row(ui, t("settings.autostart"), None, &mut autostart) {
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
                    .w_fill()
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
        if let Some(appearance) = picked_appearance {
            if appearance != self.settings.appearance {
                ui.set_appearance(appearance_from_setting(&appearance));
                self.edit_settings(|settings| {
                    settings.appearance = appearance.clone();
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
