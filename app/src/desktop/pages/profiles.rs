use cpui::{IconName, Style, Ui};

use crate::desktop::app::{Modal, TrayApp};
use crate::desktop::model;
use crate::desktop::ops::Action;
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

#[derive(Clone)]
struct RowAccount {
    name: String,
    host: String,
    port: u16,
    hub: String,
    nic: String,
    status: Option<String>,
    has_password: Option<bool>,
}

#[derive(Clone)]
struct GroupView {
    dir: String,
    label: String,
    current: bool,
    source: softether_tray_lib::client_dir::ClientSource,
    accounts: Vec<RowAccount>,
}

enum ProfileAction {
    NewAccount,
    Edit(String),
    Delete(String),
    Connect(String),
    Disconnect(String),
    SwitchConnect(String, String, String),
    OpenDir(String),
}

impl TrayApp {
    pub(super) fn page_profiles(&mut self, ui: &mut Ui<'_>) {
        let mut refresh = false;
        let mut start_service = false;
        let mut action: Option<ProfileAction> = None;
        let overview = self.overview.clone();
        let accounts = overview
            .as_ref()
            .map(|o| o.accounts.clone())
            .unwrap_or_default();
        let service_running = overview
            .as_ref()
            .map(|o| o.service_running)
            .unwrap_or(false);
        let service_starting = self.is_service_starting();
        let vpncmd_ready = overview
            .as_ref()
            .map(|o| o.vpncmd_ready)
            .unwrap_or(false);
        let snapshot_name = overview
            .as_ref()
            .and_then(|o| o.snapshot.as_ref().map(|s| s.name.clone()));

        let mut views: Vec<GroupView> = Vec::new();
        for group in &self.groups {
            let rows: Vec<RowAccount> = if group.current && !accounts.is_empty() {
                accounts
                    .iter()
                    .map(|a| RowAccount {
                        name: a.name.clone(),
                        host: a.host.clone(),
                        port: a.port.unwrap_or(443),
                        hub: a.hub.clone(),
                        nic: a.nic.clone(),
                        status: Some(a.status.clone()),
                        has_password: None,
                    })
                    .collect()
            } else {
                group
                    .accounts
                    .iter()
                    .map(|a| RowAccount {
                        name: a.name.clone(),
                        host: a.host.clone(),
                        port: a.port,
                        hub: a.hub.clone(),
                        nic: a.nic.clone(),
                        status: None,
                        has_password: Some(a.has_password),
                    })
                    .collect()
            };
            views.push(GroupView {
                dir: group.dir.clone(),
                label: group.label.clone(),
                current: group.current,
                source: group.source,
                accounts: rows,
            });
        }
        if !views.iter().any(|group| group.current) {
            let source = model::source_from_str(self.settings.client_source.as_deref());
            let rows = accounts
                .iter()
                .map(|a| RowAccount {
                    name: a.name.clone(),
                    host: a.host.clone(),
                    port: a.port.unwrap_or(443),
                    hub: a.hub.clone(),
                    nic: a.nic.clone(),
                    status: Some(a.status.clone()),
                    has_password: None,
                })
                .collect();
            views.insert(
                0,
                GroupView {
                    dir: overview
                        .as_ref()
                        .and_then(|o| o.vpn_dir.clone())
                        .unwrap_or_default(),
                    label: String::new(),
                    current: true,
                    source,
                    accounts: rows,
                },
            );
        }

        widgets::page_header(ui, t("profiles.title"), |ui| {
            ui.text(fmt(
                "profiles.accountsHint",
                &[("n", &accounts.len().to_string())],
            ))
            .text_sm()
            .muted();
            if ui
                .button("")
                .icon(IconName::Refresh)
                .ghost()
                .icon_only()
                .loading(self.refreshing)
                .disabled(self.refreshing)
                .tooltip(t("profiles.refreshTooltip"))
                .clicked()
            {
                refresh = true;
            }
            if ui
                .button(t("profiles.newAccount"))
                .primary()
                .icon(IconName::Plus)
                .disabled(self.busy.is_some())
                .clicked()
            {
                action = Some(ProfileAction::NewAccount);
            }
        });
        widgets::subtitle(ui, t("profiles.subtitle"));

        if !vpncmd_ready {
            ui.alert(format!(
                "{}{}{}",
                t("overview.vpncmdMissingPrefix"),
                "vpncmd",
                t("overview.vpncmdMissingSuffix")
            ))
            .warning();
        }
        if overview.as_ref().is_some_and(|o| !o.service_running) {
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
                        ui.text(t("profiles.serviceDown")).w_fill();
                        if ui
                            .button(t("overview.startService"))
                            .primary()
                            .small()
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

        if self.groups_loading && !self.groups_loaded {
            ui.row().gap(8).items_center().children(|ui| {
                ui.spinner().size(14);
                ui.text(t("common.saving")).text_sm().muted();
            });
        }

        for group in &views {
            let theme = ui.theme();
            let mut card = widgets::card(ui);
            if !group.current {
                card = card.style(
                    Style::column()
                        .w_fill()
                        .p(16)
                        .gap(12)
                        .bg(theme.muted)
                        .border(1, theme.border)
                        .rounded(theme.radius_lg),
                );
            }
            card.children(|ui| {
                let theme = ui.theme();
                ui.flow().w_fill().items_center().gap(8).children(|ui| {
                    if !group.label.is_empty() {
                        ui.text(&group.label).font_medium();
                    }
                    if group.current {
                        ui.badge(t("profiles.currentClient")).success();
                    } else {
                        ui.badge(t("profiles.otherClient"));
                    }
                    if group.dir.is_empty() {
                        ui.text(t("common.notFound")).text_sm().muted();
                    } else if ui
                        .button(&group.dir)
                        .link()
                        .small()
                        .tooltip(t("profiles.openDir"))
                        .clicked()
                    {
                        action = Some(ProfileAction::OpenDir(group.dir.clone()));
                    }
                });
                if group.accounts.is_empty() {
                    widgets::centered_empty(
                        ui,
                        IconName::Layers,
                        t("profiles.noAccounts"),
                        t("overview.noAccountsHint"),
                    );
                    if group.current {
                        ui.row().w_fill().justify_center().children(|ui| {
                            if ui
                                .button(t("profiles.createFirst"))
                                .primary()
                                .small()
                                .icon(IconName::Plus)
                                .disabled(self.busy.is_some())
                                .clicked()
                            {
                                action = Some(ProfileAction::NewAccount);
                            }
                        });
                    }
                } else {
                    let layout = if ui.available_width() < 470.0 {
                        Style::column()
                    } else {
                        Style::row().items_center()
                    };
                    for account in &group.accounts {
                        let active = group.current
                            && snapshot_name.as_deref() == Some(account.name.as_str());
                        let row_style = layout
                            .w_fill()
                            .gap(8)
                            .p(10)
                            .rounded(theme.radius)
                            .bg(if active {
                                theme.success.alpha(0.09)
                            } else {
                                theme.surface
                            })
                            .border(1, theme.border);
                        ui.container(row_style).children(|ui| {
                            ui.column().w_fill().gap(4).children(|ui| {
                                ui.flow().gap(6).items_center().children(|ui| {
                                    if group.current && service_running {
                                        let (kind, _, _) =
                                            model::status_tone_text(account.status.as_deref());
                                        let text = if kind == "ok" {
                                            t("status.connected").to_owned()
                                        } else if kind == "warn" {
                                            t("status.connecting").to_owned()
                                        } else {
                                            model::localize_status(account.status.as_deref())
                                        };
                                        ui.badge(text).tone(widgets::tone_for(kind));
                                    }
                                    ui.text(&account.name).font_medium();
                                    if group.current
                                        && self.settings.active_account.as_deref()
                                            == Some(account.name.as_str())
                                    {
                                        ui.badge(t("profiles.default"));
                                    }
                                    if account.has_password == Some(false) {
                                        ui.badge(t("profiles.noPassword")).warning();
                                    }
                                });
                                ui.flow().gap_x(12).gap_y(3).children(|ui| {
                                    ui.text(format!("{}:{}", account.host, account.port))
                                        .text_sm()
                                        .mono()
                                        .muted();
                                    ui.text(format!(
                                        "{} {}",
                                        t("overview.hub"),
                                        if account.hub.is_empty() {
                                            "—"
                                        } else {
                                            &account.hub
                                        }
                                    ))
                                    .text_sm()
                                    .muted();
                                    ui.text(format!(
                                        "{} {}",
                                        t("overview.interface"),
                                        if account.nic.is_empty() {
                                            "—"
                                        } else {
                                            &account.nic
                                        }
                                    ))
                                    .text_sm()
                                    .muted();
                                });
                            });
                            ui.row().gap(6).items_center().children(|ui| {
                                let busy = self.busy.is_some();
                                if group.current && service_running {
                                    let connected =
                                        model::is_account_connected(account.status.as_deref());
                                    let connecting =
                                        model::is_account_connecting(account.status.as_deref());
                                    if connected || connecting {
                                        if ui
                                            .button(t("common.disconnect"))
                                            .ghost()
                                            .small()
                                            .icon(IconName::Power)
                                            .disabled(busy)
                                            .clicked()
                                        {
                                            action = Some(ProfileAction::Disconnect(
                                                account.name.clone(),
                                            ));
                                        }
                                    } else if ui
                                        .button(t("common.connect"))
                                        .ghost()
                                        .small()
                                        .icon(IconName::Plug)
                                        .disabled(busy)
                                        .clicked()
                                    {
                                        action = Some(ProfileAction::Connect(
                                            account.name.clone(),
                                        ));
                                    }
                                    if ui
                                        .button("")
                                        .icon(IconName::Edit)
                                        .ghost()
                                        .icon_only()
                                        .small()
                                        .disabled(busy)
                                        .tooltip(t("common.edit"))
                                        .clicked()
                                    {
                                        action = Some(ProfileAction::Edit(account.name.clone()));
                                    }
                                    if ui
                                        .button("")
                                        .icon(IconName::Trash)
                                        .danger()
                                        .icon_only()
                                        .small()
                                        .disabled(busy)
                                        .tooltip(t("common.delete"))
                                        .clicked()
                                    {
                                        action =
                                            Some(ProfileAction::Delete(account.name.clone()));
                                    }
                                } else {
                                    let label = if group.current {
                                        t("common.connect")
                                    } else {
                                        t("profiles.switchAndConnect")
                                    };
                                    if ui
                                        .button(label)
                                        .ghost()
                                        .small()
                                        .icon(IconName::Plug)
                                        .disabled(busy)
                                        .clicked()
                                    {
                                        action = Some(if group.current {
                                            ProfileAction::Connect(account.name.clone())
                                        } else {
                                            ProfileAction::SwitchConnect(
                                                group.dir.clone(),
                                                group.source.as_str().to_owned(),
                                                account.name.clone(),
                                            )
                                        });
                                    }
                                }
                            });
                        });
                    }
                }
            });
        }

        if refresh {
            self.manual_refresh_announce = true;
            self.spawn_refresh(true);
        }
        if start_service {
            self.spawn_service(true);
        }
        if let Some(action) = action {
            match action {
                ProfileAction::NewAccount => self.open_account_new(),
                ProfileAction::Edit(name) => self.open_account_edit(&name),
                ProfileAction::Delete(name) => {
                    self.open_modal(Modal::DeleteAccount { name });
                }
                ProfileAction::Connect(name) => self.spawn_action(Action::Connect { name }),
                ProfileAction::Disconnect(name) => {
                    self.spawn_action(Action::Disconnect { name });
                }
                ProfileAction::SwitchConnect(dir, source, name) => {
                    self.open_modal(Modal::SwitchClient {
                        dir,
                        source,
                        connect_name: Some(name),
                    });
                }
                ProfileAction::OpenDir(dir) => {
                    if let Err(error) = crate::desktop::ops::open_dir(&dir) {
                        self.toast_error(error);
                    }
                }
            }
        }
    }
}
