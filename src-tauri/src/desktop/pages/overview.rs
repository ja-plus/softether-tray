use cpui::{Color, CursorIcon, IconName, Style, Tone, Ui};

use crate::desktop::app::{Modal, Page, TrayApp};
use crate::desktop::model;
use crate::desktop::ops::Action;
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

enum ActionChoice {
    Connect(String),
    Disconnect(String),
}

impl TrayApp {
    pub(super) fn page_overview(&mut self, ui: &mut Ui<'_>) {
        let mut refresh = false;
        let mut start_service = false;
        let mut create_nic = false;
        let mut switch_other = false;
        let mut go_profiles = false;
        let mut action: Option<ActionChoice> = None;

        widgets::page_header(ui, t("overview.title"), |ui| {
            let loading = self.refreshing;
            if ui
                .button("")
                .icon(IconName::Refresh)
                .ghost()
                .icon_only()
                .loading(loading)
                .disabled(loading)
                .tooltip(t("overview.refreshTooltip"))
                .clicked()
            {
                refresh = true;
            }
        });

        if let Some(text) = self.busy_text.clone() {
            widgets::muted_panel(ui).children(|ui| {
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.spinner().size(14);
                    ui.text(text);
                    ui.spacer();
                    if self.busy.as_deref() == Some("service") {
                        ui.text(t("overview.busyHint")).text_sm().muted();
                    }
                });
            });
        }

        if let Some(error) = self.overview_error.clone() {
            ui.alert(fmt("overview.readError", &[("error", &error)]))
                .danger()
                .title(t("overview.readErrorHint"));
        }

        let overview = self.overview.clone();
        if let Some(overview) = &overview {
            if !overview.vpncmd_ready {
                ui.alert(format!(
                    "{}{}{}",
                    t("overview.vpncmdMissingPrefix"),
                    "vpncmd",
                    t("overview.vpncmdMissingSuffix")
                ))
                .warning();
            }
            if !overview.service_running {
                widgets::muted_panel(ui).children(|ui| {
                    ui.row().w_fill().items_center().gap(12).children(|ui| {
                        ui.text(t("overview.serviceDown")).w_fill();
                        if ui
                            .button(t("overview.startService"))
                            .primary()
                            .icon(IconName::Power)
                            .disabled(self.busy.is_some())
                            .clicked()
                        {
                            start_service = true;
                        }
                    });
                });
            }
        }

        let snapshot = overview.as_ref().and_then(|o| o.snapshot.clone());
        let accounts = overview
            .as_ref()
            .map(|o| o.accounts.clone())
            .unwrap_or_default();
        let service_running = overview
            .as_ref()
            .map(|o| o.service_running)
            .unwrap_or(false);
        let vpncmd_ready = overview
            .as_ref()
            .map(|o| o.vpncmd_ready)
            .unwrap_or(false);
        let nics_empty = overview
            .as_ref()
            .map(|o| o.nics.is_empty())
            .unwrap_or(true);
        let connecting_name = accounts
            .iter()
            .find(|a| {
                a.name == self.selected_account && model::is_account_connecting(Some(&a.status))
            })
            .map(|a| a.name.clone())
            .or_else(|| {
                accounts
                    .iter()
                    .find(|a| model::is_account_connecting(Some(&a.status)))
                    .map(|a| a.name.clone())
            });

        let mut selected_account = self.selected_account.clone();
        if !accounts.iter().any(|a| a.name == selected_account) {
            let preferred = self.settings.active_account.clone();
            selected_account = preferred
                .filter(|name| accounts.iter().any(|a| &a.name == name))
                .or_else(|| accounts.first().map(|a| a.name.clone()))
                .unwrap_or_default();
        }
        let options: Vec<(String, String)> = accounts
            .iter()
            .map(|a| {
                let label = if self.settings.active_account.as_deref() == Some(a.name.as_str()) {
                    format!("{} · {}", a.name, t("profiles.default"))
                } else {
                    a.name.clone()
                };
                (a.name.clone(), label)
            })
            .collect();
        let no_nic = service_running && vpncmd_ready && nics_empty;

        let blocked_reason = if overview.is_none() {
            ""
        } else if !service_running {
            t("overview.connectNeedsService")
        } else if accounts.is_empty() {
            t("overview.connectNeedsProfile")
        } else if selected_account.is_empty() {
            t("overview.connectNeedsSelection")
        } else {
            ""
        };

        widgets::card(ui).children(|ui| {
            let theme = ui.theme();
            ui.row().w_fill().items_center().gap(20).children(|ui| {
                let (label, icon, enabled) = if let Some(snapshot) = &snapshot {
                    (
                        if self.busy.as_deref() == Some(format!("disconnect:{}", snapshot.name).as_str()) {
                            t("common.disconnecting").to_owned()
                        } else {
                            t("common.disconnect").to_owned()
                        },
                        IconName::Power,
                        self.busy.is_none(),
                    )
                } else if let Some(name) = &connecting_name {
                    (
                        if self.busy.as_deref() == Some(format!("connect:{name}").as_str()) {
                            t("common.connecting").to_owned()
                        } else if self.busy.as_deref() == Some(format!("disconnect:{name}").as_str()) {
                            t("common.disconnecting").to_owned()
                        } else {
                            t("common.disconnect").to_owned()
                        },
                        IconName::Power,
                        self.busy.is_none(),
                    )
                } else {
                    let busy_connecting =
                        self.busy.as_deref() == Some(format!("connect:{selected_account}").as_str());
                    (
                        if busy_connecting {
                            t("common.connecting").to_owned()
                        } else {
                            t("common.connect").to_owned()
                        },
                        IconName::Plug,
                        self.busy.is_none() && blocked_reason.is_empty(),
                    )
                };
                let bg = if enabled { theme.accent } else { theme.muted };
                let fg = if enabled {
                    // Keep the primary action readable on the blue Deepin/
                    // Win11 accent surface even when the platform theme's
                    // automatic contrast calculation chooses black.
                    Color::hex(0xffffff)
                } else {
                    theme.muted_foreground
                };
                let (_, response) = ui
                    .container(
                        Style::column()
                            .size(104, 104)
                            .rounded(52)
                            .items_center()
                            .justify_center()
                            .gap(6)
                            .bg(bg),
                    )
                    .hover(move |s| {
                        if enabled {
                            s.bg(theme.accent_hover)
                        } else {
                            s
                        }
                    })
                    .children_with_response(|ui| {
                        if self.busy.is_some()
                            && (self.busy.as_deref().unwrap_or("").starts_with("connect:")
                                || self.busy.as_deref().unwrap_or("").starts_with("disconnect:"))
                        {
                            ui.spinner().size(24);
                        } else {
                            ui.icon(icon).size(28).text_color(fg);
                        }
                        ui.text(&label).text_size(12).text_color(fg);
                    });
                if response.hovered() && enabled {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if response.clicked() && enabled {
                    if let Some(snapshot) = &snapshot {
                        action = Some(ActionChoice::Disconnect(snapshot.name.clone()));
                    } else if let Some(name) = &connecting_name {
                        action = Some(ActionChoice::Disconnect(name.clone()));
                    } else {
                        action = Some(ActionChoice::Connect(selected_account.clone()));
                    }
                }

                ui.column().w_fill().gap(6).children(|ui| {
                    if let Some(snapshot) = &snapshot {
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.text(&snapshot.name).text_size(20).font_medium();
                            ui.badge(t("status.connected")).success();
                        });
                        ui.row().gap(16).children(|ui| {
                            ui.text(format!("{} {}", t("overview.server"), snapshot.host))
                                .text_sm()
                                .muted();
                            ui.text(format!(
                                "{} {}",
                                t("overview.hub"),
                                if snapshot.hub.is_empty() { "—" } else { &snapshot.hub }
                            ))
                            .text_sm()
                            .muted();
                            if let Some(since) = snapshot.connected_since {
                                let seconds = (chrono::Local::now().timestamp() - since).max(0);
                                ui.text(fmt(
                                    "overview.connectedFor",
                                    &[("duration", &model::format_duration(seconds))],
                                ))
                                .text_sm()
                                .muted();
                            }
                        });
                    } else {
                        ui.row().gap(10).items_center().children(|ui| {
                            if connecting_name.is_some() {
                                ui.badge(t("status.connecting")).warning();
                            } else if service_running {
                                ui.badge(t("status.disconnected"));
                            } else {
                                ui.badge(t("status.serviceDown")).tone(Tone::Neutral);
                            }
                        });
                        if !accounts.is_empty() {
                            ui.select(&mut selected_account, &options)
                                .w(260)
                                .disabled(!service_running)
                                .changed();
                            if !blocked_reason.is_empty() {
                                ui.text(blocked_reason).text_sm().muted();
                            }
                        } else {
                            ui.column().gap(6).items_start().children(|ui| {
                                if no_nic {
                                    ui.text(t("overview.noNics")).muted();
                                    ui.text(t("overview.noNicsHint")).text_sm().muted();
                                    if ui
                                        .button(if self.nic_pending.is_some() {
                                            t("overview.creatingNic")
                                        } else {
                                            t("overview.createNic")
                                        })
                                        .primary()
                                        .small()
                                        .icon(IconName::Plus)
                                        .loading(self.nic_pending.is_some())
                                        .disabled(self.busy.is_some() || self.nic_pending.is_some())
                                        .clicked()
                                    {
                                        create_nic = true;
                                    }
                                } else {
                                    ui.text(t("overview.noAccounts")).muted();
                                    ui.text(t("overview.noAccountsHint")).text_sm().muted();
                                }
                                if let Some(source) = self.other_source.clone() {
                                    ui.text(fmt(
                                        "overview.accountsElsewhere",
                                        &[
                                            ("dir", &source.dir),
                                            ("n", &source.accounts.to_string()),
                                        ],
                                    ))
                                    .text_sm();
                                    if ui
                                        .button(t("overview.switchTo"))
                                        .primary()
                                        .small()
                                        .icon(IconName::ArrowLeftRight)
                                        .disabled(self.busy.is_some())
                                        .clicked()
                                    {
                                        switch_other = true;
                                    }
                                }
                                if ui
                                    .button(t("overview.goToProfiles"))
                                    .link()
                                    .small()
                                    .icon_end(IconName::ArrowRight)
                                    .clicked()
                                {
                                    go_profiles = true;
                                }
                            });
                        }
                    }
                });
            });
        });

        if let Some(overview) = &overview {
            if !overview.route_warnings.is_empty() {
                ui.alert(model::join_warnings(&overview.route_warnings)).warning();
            }
        }

        let rx_rates: Vec<f32> = self.rates.iter().map(|(rx, _)| *rx).collect();
        let tx_rates: Vec<f32> = self.rates.iter().map(|(_, tx)| *tx).collect();
        let current_rate = self.rates.last().copied().unwrap_or((0.0, 0.0));
        let theme = ui.theme();
        let accent = theme.accent;
        let ok = theme.success;
        let routes = overview
            .as_ref()
            .map(|o| o.routes.clone())
            .unwrap_or_default();
        let iface = overview.as_ref().and_then(|o| o.iface.clone());
        let iface_ipv4 = overview.as_ref().and_then(|o| o.iface_ipv4.clone());
        let iface_mtu = overview.as_ref().and_then(|o| o.iface_mtu);

        ui.grid(280).gap(12).children(|ui| {
            widgets::plain_card(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(t("overview.download")).text_sm().muted();
                    ui.text(fmt(
                        "overview.cumulative",
                        &[
                            (
                                "size",
                                &model::format_bytes(
                                    snapshot.as_ref().map(|s| s.rx_bytes as f64).unwrap_or(0.0),
                                ),
                            ),
                            (
                                "packets",
                                &snapshot.as_ref().map(|s| s.rx_packets).unwrap_or(0).to_string(),
                            ),
                        ],
                    ))
                    .text_sm()
                    .muted();
                });
                ui.text(model::format_rate(current_rate.0 as f64))
                    .text_size(20)
                    .font_medium();
                widgets::sparkline(ui, &rx_rates, accent);
            });

            widgets::plain_card(ui).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.text(t("overview.upload")).text_sm().muted();
                    ui.text(fmt(
                        "overview.cumulative",
                        &[
                            (
                                "size",
                                &model::format_bytes(
                                    snapshot.as_ref().map(|s| s.tx_bytes as f64).unwrap_or(0.0),
                                ),
                            ),
                            (
                                "packets",
                                &snapshot.as_ref().map(|s| s.tx_packets).unwrap_or(0).to_string(),
                            ),
                        ],
                    ))
                    .text_sm()
                    .muted();
                });
                ui.text(model::format_rate(current_rate.1 as f64))
                    .text_size(20)
                    .font_medium();
                widgets::sparkline(ui, &tx_rates, ok);
            });

            widgets::plain_card(ui).children(|ui| {
                ui.text(t("overview.routes")).text_sm().muted();
                ui.text(fmt(
                    "overview.routeCount",
                    &[("n", &routes.len().to_string())],
                ))
                .text_size(20)
                .font_medium();
                ui.text(match &iface {
                    Some(iface) => fmt("overview.viaIface", &[("iface", iface)]),
                    None => t("overview.noTunnel").to_owned(),
                })
                .text_sm()
                .muted();
                ui.column().gap(2).children(|ui| {
                    for route in routes.iter().take(4) {
                        ui.text(route).text_sm().mono().muted();
                    }
                    if routes.len() > 4 {
                        ui.text("…").text_sm().muted();
                    }
                });
            });

            if let Some(snapshot) = &snapshot {
                widgets::plain_card(ui).children(|ui| {
                    ui.text(t("overview.attributes")).text_sm().muted();
                    if let Some(iface) = &iface {
                        ui.text(format!(
                            "{} {} · {} · MTU {}",
                            t("overview.interface"),
                            iface,
                            iface_ipv4
                                .clone()
                                .unwrap_or_else(|| t("common.noIpv4").to_owned()),
                            iface_mtu
                                .map(|m| m.to_string())
                                .unwrap_or_else(|| "—".into())
                        ))
                        .text_sm();
                    }
                    ui.flow().gap(6).children(|ui| {
                        if model::is_yes(Some(&snapshot.udp_accel)) {
                            ui.badge(format!(
                                "{} {}",
                                t("overview.udpAccel"),
                                t("overview.active")
                            ))
                            .warning();
                        } else {
                            ui.badge(format!(
                                "{} {}",
                                t("overview.udpAccel"),
                                t("overview.inactive")
                            ));
                        }
                        ui.badge(fmt(
                            "overview.tcpConnections",
                            &[(
                                "n",
                                if snapshot.tcp_connections.is_empty() {
                                    "—"
                                } else {
                                    &snapshot.tcp_connections
                                },
                            )],
                        ));
                        let encrypted = model::localize_flag(Some(&snapshot.encrypted));
                        let text = if encrypted.is_empty() {
                            t("overview.encryptionUnknown").to_owned()
                        } else {
                            encrypted
                        };
                        ui.badge(text);
                    });
                });
            }
        });

        if selected_account != self.selected_account && !selected_account.is_empty() {
            self.selected_account = selected_account.clone();
        }
        if refresh {
            self.manual_refresh_announce = true;
            self.spawn_refresh(true);
        }
        if start_service {
            self.spawn_service(true);
        }
        if create_nic {
            let name = model::OVERVIEW_NIC_NAME.to_owned();
            self.request_create_nic(&name, false);
        }
        if switch_other {
            if let Some(source) = self.other_source.clone() {
                self.open_modal(Modal::SwitchClient {
                    dir: source.dir,
                    source: source.source.as_str().to_owned(),
                    connect_name: None,
                });
            }
        }
        if go_profiles && self.page != Page::Profiles {
            self.page = Page::Profiles;
            self.on_page_enter(Page::Profiles);
        }
        if let Some(action) = action {
            match action {
                ActionChoice::Connect(name) => {
                    if !name.is_empty() {
                        self.spawn_action(Action::Connect { name });
                    }
                }
                ActionChoice::Disconnect(name) => {
                    self.spawn_action(Action::Disconnect { name });
                }
            }
        }
    }
}
