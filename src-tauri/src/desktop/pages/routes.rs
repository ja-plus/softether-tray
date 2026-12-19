use cpui::{IconName, Style, Ui};

use crate::desktop::app::TrayApp;
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

impl TrayApp {
    pub(super) fn page_routes(&mut self, ui: &mut Ui<'_>) {
        let mut reset = false;
        let mut add_subnet = false;
        let mut remove_subnet: Option<String> = None;
        let mut mtu_changed = false;
        let mut dhcp_changed = false;
        let mut verify = false;

        widgets::page_header(ui, t("settings.routesTitle"), |ui| {
            widgets::info_icon(ui, t("settings.routesIntro"));
            if ui
                .button(t("settings.restoreDefaults"))
                .ghost()
                .small()
                .icon(IconName::RotateCcw)
                .clicked()
            {
                reset = true;
            }
        });

        widgets::card(ui).children(|ui| {
            let theme = ui.theme();
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text(t("settings.subnetSection")).font_medium();
                ui.badge(self.settings.routes.subnets.len().to_string());
                ui.spacer();
                ui.text(t("settings.subnetSectionHint")).text_sm().muted();
            });

            if self.settings.routes.subnets.is_empty() {
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(14)
                        .items_center()
                        .border(1, theme.border_strong)
                        .rounded(theme.radius)
                        .border_dashed(),
                )
                .children(|ui| {
                    ui.text(t("settings.noSubnets")).text_sm().muted();
                });
            } else {
                ui.flow().gap(8).children(|ui| {
                    for subnet in self.settings.routes.subnets.clone() {
                        let pending =
                            self.pending_remove_subnet.as_deref() == Some(subnet.as_str());
                        let bg = if pending {
                            theme.danger.alpha(0.10)
                        } else {
                            theme.accent.alpha(0.09)
                        };
                        let border = if pending {
                            theme.danger.alpha(0.45)
                        } else {
                            theme.accent.alpha(0.30)
                        };
                        ui.container(
                            Style::row()
                                .items_center()
                                .gap(6)
                                .px(8)
                                .py(4)
                                .rounded(theme.radius)
                                .bg(bg)
                                .border(1, border),
                        )
                        .children(|ui| {
                            ui.container(
                                Style::row()
                                    .size(6, 6)
                                    .rounded(3)
                                    .bg(if pending {
                                        theme.danger
                                    } else {
                                        theme.accent
                                    }),
                            )
                            .children(|_| {});
                            ui.text(&subnet).text_sm().mono();
                            let label = if pending {
                                t("settings.removeSubnetHint")
                            } else {
                                ""
                            };
                            if pending {
                                if ui.button(label).danger().small().icon(IconName::Close).clicked()
                                {
                                    remove_subnet = Some(subnet.clone());
                                }
                            } else if ui
                                .button("")
                                .icon(IconName::Close)
                                .ghost()
                                .icon_only()
                                .small()
                                .tooltip(t("settings.removeSubnetHint"))
                                .clicked()
                            {
                                remove_subnet = Some(format!("!{subnet}"));
                            }
                        });
                    }
                });
            }

            ui.row().w_fill().gap(8).items_center().children(|ui| {
                if ui
                    .text_input(&mut self.new_subnet)
                    .placeholder(t("settings.subnetPlaceholder"))
                    .w(300)
                    .submitted()
                {
                    add_subnet = true;
                }
                if ui
                    .button(t("settings.add"))
                    .primary()
                    .icon(IconName::Plus)
                    .disabled(self.new_subnet.trim().is_empty())
                    .clicked()
                {
                    add_subnet = true;
                }
            });
            if let Some(error) = self.subnet_error.clone() {
                ui.alert(error).danger();
            }

            ui.separator();

            ui.text(t("settings.tunnelSection")).font_medium();
            ui.row().w_fill().gap(20).items_start().children(|ui| {
                ui.column().gap(6).children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui.text(t("settings.mtu")).text_sm();
                        widgets::info_icon(ui, t("settings.mtuHint"));
                    });
                    ui.row().gap(8).items_center().children(|ui| {
                        if ui
                            .number_input(&mut self.settings.routes.mtu, 576..=1500)
                            .step(10)
                            .w(140)
                            .changed()
                        {
                            mtu_changed = true;
                        }
                        ui.text(t("settings.mtuUnit")).text_sm().muted();
                    });
                });
                ui.container(
                    Style::row()
                        .w_fill()
                        .items_center()
                        .gap(10)
                        .p(10)
                        .rounded(theme.radius)
                        .bg(theme.muted)
                        .border(1, theme.border),
                )
                .children(|ui| {
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.text(t("settings.flushAddr"));
                        ui.text(format!(
                            "{}dhclient -1{}",
                            t("settings.dhcpHintPrefix"),
                            t("settings.dhcpHintMid")
                        ))
                        .text_sm()
                        .muted();
                    });
                    if ui.switch(&mut self.settings.routes.dhcp, "").changed() {
                        dhcp_changed = true;
                    }
                });
            });

            ui.separator();
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(softether_tray_lib::i18n::tr("验证路由", "Verify routes")).font_medium();
                    ui.text(softether_tray_lib::i18n::tr(
                        "检查设置里的网段是否经 VPN 转发",
                        "Check whether the configured subnets route through the VPN",
                    ))
                    .text_sm()
                    .muted();
                });
                if ui
                    .button(softether_tray_lib::i18n::tr("开始验证", "Verify routes"))
                    .outline()
                    .small()
                    .icon(IconName::ShieldCheck)
                    .loading(self.routes_running)
                    .disabled(self.routes_running)
                    .clicked()
                {
                    verify = true;
                }
            });
            if let Some(error) = self.route_error.clone() {
                ui.alert(error).danger();
            }
            if let Some(report) = self.route_report.clone() {
                ui.alert(&report.summary)
                    .success();
                for check in &report.checks {
                    let tone = match check.state.as_str() {
                        "ok" => cpui::Tone::Success,
                        "dead" => cpui::Tone::Danger,
                        _ => cpui::Tone::Warning,
                    };
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(&check.subnet).text_sm().mono().w(150);
                        ui.badge(&check.state).tone(tone);
                        ui.text(&check.detail).text_sm().muted().w_fill();
                    });
                }
            }
        });

        self.auto_status_bar(ui, "settings.autoSaveHint");

        if reset {
            self.edit_settings(|settings| {
                let defaults = softether_tray_lib::settings::RouteConfig::default();
                settings.routes.subnets = defaults.subnets;
                settings.routes.mtu = defaults.mtu;
                settings.routes.dhcp = defaults.dhcp;
            });
            self.pending_remove_subnet = None;
            self.pending_remove_at = None;
            self.subnet_error = None;
        }
        if add_subnet {
            let value = self.new_subnet.trim().to_owned();
            if !value.is_empty() {
                let valid = value
                    .split_once('/')
                    .is_some_and(|(addr, _)| addr.split('.').count() == 4)
                    && softether_tray_lib::settings::validate_subnet(&value).is_ok();
                if !valid {
                    self.subnet_error = Some(fmt(
                        "settings.subnetError",
                        &[("value", &value)],
                    ));
                } else {
                    if !self.settings.routes.subnets.iter().any(|s| s == &value) {
                        self.settings.routes.subnets.push(value);
                        self.mark_settings_dirty();
                    }
                    self.new_subnet.clear();
                    self.subnet_error = None;
                }
            }
        }
        if let Some(value) = remove_subnet {
            if let Some(name) = value.strip_prefix('!') {
                self.pending_remove_subnet = Some(name.to_owned());
                self.pending_remove_at = Some(std::time::Instant::now());
            } else {
                self.settings.routes.subnets.retain(|s| s != &value);
                self.pending_remove_subnet = None;
                self.pending_remove_at = None;
                self.mark_settings_dirty();
            }
        }
        if mtu_changed || dhcp_changed {
            self.mark_settings_dirty();
        }
        if verify {
            self.request_verify_routes();
        }
    }
}
