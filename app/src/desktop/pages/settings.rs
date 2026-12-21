use cpui::{Style, Ui};

use crate::desktop::app::{appearance_from_setting, TrayApp};
use crate::desktop::strings::t;
use crate::desktop::widgets;

/// One settings choice rendered as a toggle group; clicking the active item is
/// ignored so there is always a selected value.
fn setting_toggle_row(
    ui: &mut Ui<'_>,
    label: &str,
    options: &[(&str, &str)],
    current: &str,
) -> Option<String> {
    let layout = if ui.available_width() >= 500.0 {
        Style::row().items_center().justify_between()
    } else {
        Style::column()
    };
    let mut picked = None;
    ui.container(layout.w_fill().gap(8)).children(|ui| {
        ui.text(label).font_medium();
        let mut value = Some(current.to_owned());
        let changed = ui
            .toggle_group(&mut value)
            .outline()
            .aria_label(label)
            .children(|group| {
                for &(id, text) in options {
                    group.item(id.to_owned(), text);
                }
            });
        if changed {
            if value.is_some() {
                picked = value;
            } else {
                ui.request_repaint();
            }
        }
    });
    picked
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
            picked_locale = setting_toggle_row(
                ui,
                t("settings.language"),
                &language,
                &self.settings.locale,
            );
            picked_appearance = setting_toggle_row(
                ui,
                t("settings.appearance"),
                &appearance,
                &self.settings.appearance,
            );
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
            let wide = ui.available_width() >= 500.0;
            let layout = if wide {
                Style::row().items_center().justify_between()
            } else {
                Style::column()
            };
            ui.container(layout.w_fill().gap(8)).children(|ui| {
                ui.text(t("settings.activeAccount")).font_medium();
                let select = ui.select(&mut truncated_account, &account_options);
                let select = if wide { select.w(280) } else { select.w_fill() };
                if select.changed() {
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

        self.auto_status_bar(ui, None);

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
