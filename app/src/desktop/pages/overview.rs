use cpui::{BoxShadow, Color, CursorIcon, IconName, Style, Tone, Ui};

use crate::desktop::app::{Modal, Page, TrayApp};
use crate::desktop::model;
use crate::desktop::ops::Action;
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

enum ActionChoice {
    Connect(String),
    Disconnect(String),
}

fn traffic_card(
    ui: &mut Ui<'_>,
    icon: IconName,
    title: &str,
    color: Color,
    rates: Vec<f32>,
    bytes: u64,
    packets: u64,
) {
    widgets::plain_card(ui).children(|ui| {
        ui.row().items_center().gap(6).children(|ui| {
            ui.icon(icon).size(17).text_color(color);
            ui.text(title).font_medium();
        });
        ui.column().w_fill().gap(2).children(|ui| {
            let rate = rates.last().copied().unwrap_or_default();
            ui.text(model::format_rate(rate as f64))
                .text_size(22)
                .font_semibold();
            let total = fmt(
                "overview.cumulative",
                &[
                    ("size", &model::format_bytes(bytes as f64)),
                    ("packets", &packets.to_string()),
                ],
            );
            ui.text(&total)
                .text_sm()
                .muted()
                .w_fill()
                .truncate()
                .tooltip(&total);
        });
        widgets::sparkline(ui, rates, color);
    });
}

fn endpoint(ui: &mut Ui<'_>, host: &str, hub: &str) {
    let width = ui.available_width();
    ui.flow().w_fill().gap_x(18).gap_y(4).children(|ui| {
        for (icon, label, value) in [
            (IconName::Globe, t("overview.server"), host),
            (IconName::Layers, t("overview.hub"), hub),
        ] {
            ui.row().max_w(width).items_center().gap(5).children(|ui| {
                let muted = ui.theme().muted_foreground;
                ui.icon(icon).size(14).text_color(muted);
                let value = if value.is_empty() { "—" } else { value };
                ui.text(format!("{label}  {value}"))
                    .text_sm()
                    .truncate()
                    .tooltip(value);
            });
        }
    });
}

impl TrayApp {
    pub(super) fn page_overview(&mut self, ui: &mut Ui<'_>) {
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
                self.manual_refresh_announce = true;
                self.spawn_refresh(true);
            }
        });

        let busy = self.busy.as_deref();
        let changing_connection =
            busy.is_some_and(|key| key.starts_with("connect:") || key.starts_with("disconnect:"));
        if let Some(text) = self.busy_text.as_deref().filter(|_| !changing_connection) {
            widgets::muted_panel(ui).children(|ui| {
                ui.flow().w_fill().items_center().gap(8).children(|ui| {
                    ui.spinner().size(14);
                    ui.text(text);
                    if busy == Some("service") {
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

        let Some(overview) = self.overview.as_ref() else {
            if self.overview_error.is_none() {
                ui.row().w_fill().py(32).justify_center().children(|ui| {
                    ui.spinner();
                });
            }
            return;
        };
        let service_starting = self.is_service_starting();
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
            if service_starting {
                widgets::muted_panel(ui).children(|ui| {
                    ui.flow().w_fill().items_center().gap(8).children(|ui| {
                        ui.spinner().size(14);
                        ui.text(t("overview.startingService"));
                    });
                });
            } else {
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

        let snapshot = overview.snapshot.as_deref();
        let accounts = &overview.accounts;
        let service_running = overview.service_running;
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
        let no_nic = service_running && overview.vpncmd_ready && overview.nics.is_empty();
        let blocked_reason = if !service_running {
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
            let gap = if ui.available_width() < 440.0 { 12 } else { 20 };
            ui.row().w_fill().items_center().gap(gap).children(|ui| {
                let (label, icon, enabled) = if let Some(snapshot) = snapshot {
                    (
                        if self.busy.as_deref()
                            == Some(format!("disconnect:{}", snapshot.name).as_str())
                        {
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
                        } else if self.busy.as_deref()
                            == Some(format!("disconnect:{name}").as_str())
                        {
                            t("common.disconnecting").to_owned()
                        } else {
                            t("common.disconnect").to_owned()
                        },
                        IconName::Power,
                        self.busy.is_none(),
                    )
                } else {
                    let busy_connecting = self.busy.as_deref()
                        == Some(format!("connect:{selected_account}").as_str());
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
                let halo = if enabled {
                    bg.alpha(0.12)
                } else {
                    theme.border.alpha(0.4)
                };
                let (_, response) = ui
                    .container(
                        Style::column()
                            .size(96, 96)
                            .rounded(48)
                            .items_center()
                            .justify_center()
                            .gap(6)
                            .bg(bg)
                            .box_shadow(BoxShadow::new(0, halo).spread(5)),
                    )
                    .hover(move |s| if enabled { s.bg(theme.accent_hover) } else { s })
                    .children_with_response(|ui| {
                        if changing_connection {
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
                    if let Some(snapshot) = snapshot {
                        action = Some(ActionChoice::Disconnect(snapshot.name.clone()));
                    } else if let Some(name) = &connecting_name {
                        action = Some(ActionChoice::Disconnect(name.clone()));
                    } else {
                        action = Some(ActionChoice::Connect(selected_account.clone()));
                    }
                }

                ui.column().w_fill().gap(9).children(|ui| {
                    if let Some(snapshot) = snapshot {
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            ui.badge(t("status.connected")).success();
                            if let Some(since) = snapshot.connected_since {
                                let seconds = (chrono::Local::now().timestamp() - since).max(0);
                                let muted = ui.theme().muted_foreground;
                                ui.icon(IconName::Clock).size(14).text_color(muted);
                                ui.text(model::format_duration(seconds)).text_sm().muted();
                            }
                        });
                        ui.text(&snapshot.name)
                            .text_size(20)
                            .font_semibold()
                            .w_fill()
                            .truncate()
                            .tooltip(&snapshot.name);
                        endpoint(ui, &snapshot.host, &snapshot.hub);
                    } else {
                        ui.row().gap(10).items_center().children(|ui| {
                            if connecting_name.is_some() {
                                ui.badge(t("status.connecting")).warning();
                            } else if service_starting {
                                ui.badge(t("status.starting")).warning();
                            } else if service_running {
                                ui.badge(t("status.disconnected"));
                            } else {
                                ui.badge(t("status.serviceDown")).tone(Tone::Neutral);
                            }
                        });
                        if !accounts.is_empty() {
                            ui.column().w_fill().max_w(420).children(|ui| {
                                ui.select(&mut selected_account, &options)
                                    .w_fill()
                                    .disabled(!service_running)
                                    .changed();
                            });
                            if let Some(account) =
                                accounts.iter().find(|a| a.name == selected_account)
                            {
                                endpoint(ui, &account.host, &account.hub);
                            }
                            if !blocked_reason.is_empty() {
                                ui.text(blocked_reason).text_sm().muted();
                            }
                        } else if service_starting {
                            ui.column().gap(6).items_start().children(|ui| {
                                ui.text(t("overview.startingService")).muted();
                                ui.text(t("overview.startingServiceHint")).text_sm().muted();
                            });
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

        if !overview.route_warnings.is_empty() {
            ui.alert(model::join_warnings(&overview.route_warnings))
                .warning();
        }

        let (rx_rates, tx_rates) = self.rates.iter().copied().unzip();
        let theme = ui.theme();
        let routes = &overview.routes;
        let iface = overview.iface.as_deref();
        ui.row().w_fill().items_stretch().gap(14).children(|ui| {
            traffic_card(
                ui,
                IconName::ArrowDown,
                t("overview.download"),
                theme.accent,
                rx_rates,
                snapshot.map_or(0, |s| s.rx_bytes),
                snapshot.map_or(0, |s| s.rx_packets),
            );
            traffic_card(
                ui,
                IconName::ArrowUp,
                t("overview.upload"),
                theme.success,
                tx_rates,
                snapshot.map_or(0, |s| s.tx_bytes),
                snapshot.map_or(0, |s| s.tx_packets),
            );
        });

        widgets::plain_card(ui).children(|ui| {
            ui.flow().w_fill().gap(8).items_center().children(|ui| {
                ui.icon(IconName::Diagram).size(17).text_color(theme.accent);
                ui.text(t("overview.routes")).font_medium();
                ui.badge(fmt(
                    "overview.routeCount",
                    &[("n", &routes.len().to_string())],
                ));
                ui.text(match iface {
                    Some(iface) => fmt("overview.viaIface", &[("iface", iface)]),
                    None => t("overview.noTunnel").to_owned(),
                })
                .text_sm()
                .muted();
            });
            if !routes.is_empty() {
                ui.flow().w_fill().gap_x(18).gap_y(4).children(|ui| {
                    for route in routes.iter().take(4) {
                        ui.text(route).text_sm().mono().muted();
                    }
                    if routes.len() > 4 {
                        ui.text("…").text_sm().muted();
                    }
                });
            }

            if let Some(snapshot) = snapshot {
                ui.separator();
                ui.flow().w_fill().gap(8).items_center().children(|ui| {
                    ui.icon(IconName::Server).size(17).text_color(theme.accent);
                    ui.text(t("overview.attributes")).font_medium();
                    if let Some(iface) = iface {
                        ui.text(format!(
                            "{} {} · {} · MTU {}",
                            t("overview.interface"),
                            iface,
                            overview.iface_ipv4.as_deref().unwrap_or(t("common.noIpv4")),
                            overview
                                .iface_mtu
                                .map(|m| m.to_string())
                                .unwrap_or_else(|| "—".into())
                        ))
                        .text_sm()
                        .muted();
                    }
                });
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
                        fmt("overview.encryption", &[("state", &encrypted)])
                    };
                    ui.badge(text);
                });
            }
        });

        if selected_account != self.selected_account && !selected_account.is_empty() {
            self.selected_account = selected_account.clone();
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
