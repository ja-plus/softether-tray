use cpui::{IconName, Ui};

use crate::desktop::app::{Modal, TrayApp};
use crate::desktop::model;
use crate::desktop::ops::Msg;
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

enum ModalOutcome {
    None,
    Cancel,
    Quit,
    DeleteAccount(String),
    DeleteNic(String),
    SwitchClient {
        dir: String,
        source: String,
        connect_name: Option<String>,
    },
    SaveAccount,
    CreateNic {
        name: String,
        return_to_account: bool,
    },
}

impl TrayApp {
    pub fn open_account_new(&mut self) {
        let nic = self
            .overview
            .as_ref()
            .and_then(|o| o.nics.first().map(|n| n.name.clone()))
            .unwrap_or_default();
        self.account = crate::desktop::app::AccountForm {
            nic,
            ..Default::default()
        };
        self.account_loading = false;
        self.account_saving = false;
        self.open_modal(Modal::AccountEdit);
    }

    pub fn open_account_edit(&mut self, name: &str) {
        let nic = self
            .overview
            .as_ref()
            .and_then(|o| o.nics.first().map(|n| n.name.clone()))
            .unwrap_or_default();
        self.account = crate::desktop::app::AccountForm {
            editing: Some(name.to_owned()),
            nic,
            ..Default::default()
        };
        self.account_loading = true;
        self.account_saving = false;
        self.open_modal(Modal::AccountEdit);
        let settings = self.settings.clone();
        let name = name.to_owned();
        self.spawn(move || {
            let result = softether_tray_lib::vpn::account_detail(&settings, &name);
            Msg::AccountDetail { name, result }
        });
    }

    pub fn open_nic_name_modal(&mut self, return_to_account: bool) {
        self.nic_name_input = self.desired_nic_suggestion();
        self.open_modal(Modal::NicName { return_to_account });
    }

    pub fn render_modal(&mut self, ui: &mut Ui<'_>) {
        let Some(modal) = self.modal.clone() else {
            if ui.is_dialog_open("modal") {
                ui.close_dialog("modal");
            }
            return;
        };
        if self.modal_just_opened {
            ui.open_dialog("modal");
            self.modal_just_opened = false;
        }
        let outcome;
        let mut open_nic_from_account = false;

        match &modal {
            Modal::QuitConfirm => {
                outcome = confirm_dialog(
                    ui,
                    t("app.quitTitle"),
                    t("app.quitBody"),
                    t("app.quit"),
                    true,
                    ModalOutcome::Quit,
                );
            }
            Modal::DeleteAccount { name } => {
                let body = format!(
                    "{}{}{}",
                    t("profiles.deletePrefix"),
                    name,
                    t("profiles.deleteSuffix")
                );
                outcome = confirm_dialog(
                    ui,
                    t("profiles.deleteTitle"),
                    &body,
                    t("common.delete"),
                    true,
                    {
                        let name = name.clone();
                        ModalOutcome::DeleteAccount(name)
                    },
                );
            }
            Modal::DeleteNic { name } => {
                let body = fmt("nic.deleteBody", &[("name", name)]);
                outcome = confirm_dialog(
                    ui,
                    t("nic.deleteTitle"),
                    &body,
                    t("common.delete"),
                    true,
                    {
                        let name = name.clone();
                        ModalOutcome::DeleteNic(name)
                    },
                );
            }
            Modal::SwitchClient {
                dir,
                source,
                connect_name,
            } => {
                let (title, body, confirm) = match connect_name {
                    Some(name) => (
                        t("profiles.switchConnectTitle").to_owned(),
                        fmt(
                            "profiles.switchConnectBody",
                            &[("name", name), ("dir", dir)],
                        ),
                        t("profiles.switchAndConnect").to_owned(),
                    ),
                    None => (
                        t("overview.switchTitle").to_owned(),
                        t("overview.switchBody").to_owned(),
                        t("overview.switchConfirm").to_owned(),
                    ),
                };
                let action = ModalOutcome::SwitchClient {
                    dir: dir.clone(),
                    source: source.clone(),
                    connect_name: connect_name.clone(),
                };
                outcome = confirm_dialog(ui, &title, &body, &confirm, true, action);
            }
            Modal::AccountEdit => {
                let editing = self.account.editing.clone();
                let title = match &editing {
                    Some(name) => fmt("account.editTitle", &[("name", name)]),
                    None => t("account.newTitle").to_owned(),
                };
                let loading = self.account_loading;
                let saving = self.account_saving;
                let result = ui
                    .dialog("modal")
                    .title(&title)
                    .children(|ui| {
                        let mut outcome = ModalOutcome::None;
                        // Keep the dialog title and action row outside this
                        // viewport. Only the form body should move when the
                        // account form is taller than the available space.
                        let form_height = (ui.window_size().1 - 180.0).clamp(140.0, 560.0);
                        ui.scroll().w_fill().h(form_height).gap(12).children(|ui| {
                            if loading {
                                ui.row().gap(8).items_center().children(|ui| {
                                    ui.spinner().size(14);
                                    ui.text(t("account.loading")).text_sm().muted();
                                });
                            } else {
                                ui.row().w_fill().gap(12).items_start().children(|ui| {
                                    ui.field(t("account.name"))
                                        .required()
                                        .children(|ui| {
                                            ui.text_input(&mut self.account.name)
                                                .placeholder(t("account.namePlaceholder"))
                                                .w_fill();
                                        });
                                    ui.field(t("account.port")).required().children(|ui| {
                                        ui.number_input(&mut self.account.port, 1..=65535).w_fill();
                                    });
                                });
                                ui.field(t("account.host"))
                                    .description(t("account.hostHint"))
                                    .required()
                                    .children(|ui| {
                                        ui.text_input(&mut self.account.host)
                                            .placeholder(t("account.hostPlaceholder"))
                                            .w_fill();
                                    });
                                ui.row().w_fill().gap(12).items_start().children(|ui| {
                                    ui.field(t("account.hub"))
                                        .required()
                                        .children(|ui| {
                                            ui.text_input(&mut self.account.hub)
                                                .placeholder(t("account.hubPlaceholder"))
                                                .w_fill();
                                        });
                                    ui.field(t("account.user"))
                                        .required()
                                        .children(|ui| {
                                            ui.text_input(&mut self.account.user)
                                                .placeholder(t("account.userPlaceholder"))
                                                .w_fill();
                                        });
                                });
                                let password_label = if editing.is_some() {
                                    format!(
                                        "{}{}",
                                        t("account.password"),
                                        t("account.passwordKeep")
                                    )
                                } else {
                                    t("account.password").to_owned()
                                };
                                ui.field(password_label).children(|ui| {
                                    ui.text_input(&mut self.account.password)
                                        .password()
                                        .revealable()
                                        .placeholder(t("account.passwordPlaceholder"))
                                        .w_fill();
                                });
                                let nic_names: Vec<String> = self
                                    .overview
                                    .as_ref()
                                    .map(|o| model::nic_names(&o.nics))
                                    .unwrap_or_default();
                                let nic_options: Vec<(String, String)> = if nic_names.is_empty() {
                                    vec![(String::new(), t("account.noNic").to_owned())]
                                } else {
                                    nic_names
                                        .iter()
                                        .map(|name| (name.clone(), name.clone()))
                                        .collect()
                                };
                                ui.row().w_fill().gap(8).items_end().children(|ui| {
                                    ui.field(t("account.nic")).children(|ui| {
                                        let mut selected = self.account.nic.clone();
                                        if ui
                                            .select(&mut selected, &nic_options)
                                            .w_fill()
                                            .changed()
                                        {
                                            self.account.nic = selected;
                                        }
                                    });
                                    if ui
                                        .button(t("account.createNic"))
                                        .ghost()
                                        .icon(IconName::Plus)
                                        .disabled(self.busy.is_some() || self.nic_pending.is_some())
                                        .loading(self.nic_pending.is_some())
                                        .clicked()
                                    {
                                        open_nic_from_account = true;
                                    }
                                });
                                ui.separator();
                                ui.flow().gap(12).items_center().children(|ui| {
                                    ui.switch(&mut self.account.encrypted, t("account.tls"));
                                    ui.switch(&mut self.account.compress, t("account.compress"));
                                });
                                ui.row().gap(8).items_center().children(|ui| {
                                    ui.switch(
                                        &mut self.account.no_udp_accel,
                                        t("account.noUdpAccel"),
                                    );
                                    widgets::info_icon(ui, t("account.udpTip"));
                                });
                                ui.field(t("account.maxTcp")).children(|ui| {
                                    ui.number_input(&mut self.account.max_tcp, 1..=32).w(110);
                                });
                            }
                        });
                        ui.separator();
                        ui.row().w_fill().justify_end().gap(8).children(|ui| {
                            if ui
                                .button(t("common.cancel"))
                                .outline()
                                .disabled(saving)
                                .clicked()
                            {
                                outcome = ModalOutcome::Cancel;
                            }
                            if ui
                                .button(if saving {
                                    t("common.saving")
                                } else {
                                    t("common.save")
                                })
                                .primary()
                                .loading(saving)
                                .disabled(
                                    !self.account.can_save() || saving || loading,
                                )
                                .clicked()
                            {
                                outcome = ModalOutcome::SaveAccount;
                            }
                        });
                        outcome
                    })
                    .unwrap_or(ModalOutcome::None);
                outcome = result;
            }
            Modal::NicName { return_to_account } => {
                let return_to_account = *return_to_account;
                let pending = self.nic_pending.is_some();
                let result = ui
                    .dialog("modal")
                    .title(t("nic.newTitle"))
                    .children(|ui| {
                        let mut outcome = ModalOutcome::None;
                        ui.field(t("nic.nameLabel"))
                            .description(t("nic.nameHint"))
                            .required()
                            .children(|ui| {
                                ui.text_input(&mut self.nic_name_input)
                                    .placeholder(t("nic.newPlaceholder"))
                                    .autofocus()
                                    .w_fill();
                            });
                        ui.separator();
                        ui.row().w_fill().justify_end().gap(8).children(|ui| {
                            if ui
                                .button(t("common.cancel"))
                                .outline()
                                .disabled(pending)
                                .clicked()
                            {
                                outcome = ModalOutcome::Cancel;
                            }
                            if ui
                                .button(if pending {
                                    t("common.saving")
                                } else {
                                    t("common.create")
                                })
                                .primary()
                                .loading(pending)
                                .disabled(pending || self.nic_name_input.trim().is_empty())
                                .clicked()
                            {
                                outcome = ModalOutcome::CreateNic {
                                    name: self.nic_name_input.trim().to_owned(),
                                    return_to_account,
                                };
                            }
                        });
                        outcome
                    })
                    .unwrap_or(ModalOutcome::None);
                outcome = result;
            }
        }

        if open_nic_from_account {
            self.open_nic_name_modal(true);
            return;
        }

        let dismissed = ui.dialog_dismissed("modal");
        if matches!(outcome, ModalOutcome::None) && dismissed {
            if matches!(
                &modal,
                Modal::NicName {
                    return_to_account: true,
                    ..
                }
            ) {
                self.modal = Some(Modal::AccountEdit);
                self.modal_just_opened = true;
            } else {
                self.modal = None;
            }
            return;
        }

        match outcome {
            ModalOutcome::None => {}
            ModalOutcome::Cancel => {
                if matches!(
                    &modal,
                    Modal::NicName {
                        return_to_account: true,
                        ..
                    }
                ) {
                    ui.close_dialog("modal");
                    self.modal = Some(Modal::AccountEdit);
                    self.modal_just_opened = true;
                } else {
                    ui.close_dialog("modal");
                    self.modal = None;
                }
            }
            ModalOutcome::Quit => {
                ui.close_dialog("modal");
                self.modal = None;
                self.request_quit();
            }
            ModalOutcome::DeleteAccount(name) => {
                ui.close_dialog("modal");
                self.modal = None;
                self.request_delete_account(&name);
            }
            ModalOutcome::DeleteNic(name) => {
                ui.close_dialog("modal");
                self.modal = None;
                self.request_delete_nic(&name);
            }
            ModalOutcome::SwitchClient {
                dir,
                source,
                connect_name,
            } => {
                ui.close_dialog("modal");
                self.modal = None;
                self.spawn_switch_client(&dir, &source, connect_name);
            }
            ModalOutcome::SaveAccount => {
                self.request_save_account();
            }
            ModalOutcome::CreateNic {
                name,
                return_to_account,
            } => {
                if !name.is_empty() && self.nic_pending.is_none() {
                    self.request_create_nic(&name, return_to_account);
                }
            }
        }
    }
}

fn confirm_dialog(
    ui: &mut Ui<'_>,
    title: &str,
    body: &str,
    confirm: &str,
    danger: bool,
    action: ModalOutcome,
) -> ModalOutcome {
    let result = ui
        .dialog("modal")
        .title(title)
        .children(|ui| {
            let mut outcome = ModalOutcome::None;
            ui.text(body);
            ui.separator();
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button(t("common.cancel")).outline().clicked() {
                    outcome = ModalOutcome::Cancel;
                }
                let button = ui.button(confirm);
                let button = if danger {
                    button.danger()
                } else {
                    button.primary()
                };
                if button.clicked() {
                    outcome = match &action {
                        ModalOutcome::Quit => ModalOutcome::Quit,
                        ModalOutcome::DeleteAccount(name) => {
                            ModalOutcome::DeleteAccount(name.clone())
                        }
                        ModalOutcome::DeleteNic(name) => ModalOutcome::DeleteNic(name.clone()),
                        ModalOutcome::SwitchClient {
                            dir,
                            source,
                            connect_name,
                        } => ModalOutcome::SwitchClient {
                            dir: dir.clone(),
                            source: source.clone(),
                            connect_name: connect_name.clone(),
                        },
                        _ => ModalOutcome::None,
                    };
                }
            });
            outcome
        })
        .unwrap_or(ModalOutcome::None);
    result
}
