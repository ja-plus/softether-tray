use cpui::{IconName, Style, Ui};

use crate::desktop::app::{Modal, TrayApp};
use crate::desktop::strings::t;
use crate::desktop::widgets;

enum NicActionUi {
    Toggle(String, bool),
    Delete(String),
}

impl TrayApp {
    pub(super) fn page_nic(&mut self, ui: &mut Ui<'_>) {
        let mut open_create = false;
        let mut action: Option<NicActionUi> = None;
        let service_ready = self
            .overview
            .as_ref()
            .map(|o| o.service_running && o.vpncmd_ready)
            .unwrap_or(false);
        let service_starting = self.is_service_starting();
        let nics = self
            .overview
            .as_ref()
            .map(|o| (*o.nics).clone())
            .unwrap_or_default();

        widgets::page_header(ui, t("nic.title"), |ui| {
            widgets::info_icon(ui, t("nic.intro"));
            let disabled = !service_ready || self.nic_pending.is_some();
            if ui
                .button(t("nic.create"))
                .primary()
                .icon(IconName::Plus)
                .disabled(disabled)
                .tooltip(if service_ready {
                    t("nic.nameHint")
                } else if service_starting {
                    t("overview.startingService")
                } else {
                    t("nic.needService")
                })
                .clicked()
            {
                open_create = true;
            }
        });

        widgets::card(ui).children(|ui| {
            if !service_ready {
                if service_starting {
                    ui.row().w_fill().items_center().gap(8).children(|ui| {
                        ui.spinner().size(14);
                        ui.text(t("overview.startingService"));
                    });
                } else {
                    widgets::centered_empty(ui, IconName::Server, t("nic.needService"), t("nic.intro"));
                }
            } else if nics.is_empty() {
                widgets::centered_empty(ui, IconName::Server, t("nic.empty"), t("nic.intro"));
            } else {
                let pending = self.nic_pending.clone();
                let busy = pending.is_some();
                for nic in &nics {
                    let theme = ui.theme();
                    ui.container(
                        Style::row()
                            .w_fill()
                            .items_center()
                            .gap(12)
                            .p(10)
                            .rounded(theme.radius)
                            .border(1, theme.border),
                    )
                    .children(|ui| {
                        ui.column().w_fill().gap(4).children(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(&nic.name).font_medium();
                                if nic.enabled {
                                    ui.badge(t("common.enabled")).success();
                                } else {
                                    ui.badge(t("common.disabled"));
                                }
                            });
                            if !nic.mac.is_empty() {
                                ui.text(&nic.mac).text_sm().mono().muted();
                            }
                        });
                        ui.row().gap(8).items_center().children(|ui| {
                            let is_pending = pending.as_deref() == Some(nic.name.as_str());
                            if ui
                                .button(if nic.enabled {
                                    t("nic.disable")
                                } else {
                                    t("nic.enable")
                                })
                                .ghost()
                                .small()
                                .icon(IconName::Power)
                                .loading(is_pending)
                                .disabled(busy)
                                .clicked()
                            {
                                action = Some(NicActionUi::Toggle(nic.name.clone(), !nic.enabled));
                            }
                            if ui
                                .button(t("nic.delete"))
                                .danger()
                                .small()
                                .icon(IconName::Trash)
                                .disabled(busy)
                                .clicked()
                            {
                                action = Some(NicActionUi::Delete(nic.name.clone()));
                            }
                        });
                    });
                }
            }
        });

        if open_create {
            self.open_nic_name_modal(false);
        }
        if let Some(action) = action {
            match action {
                NicActionUi::Toggle(name, enabled) => self.request_toggle_nic(&name, enabled),
                NicActionUi::Delete(name) => {
                    self.open_modal(Modal::DeleteNic { name });
                }
            }
        }
    }
}
