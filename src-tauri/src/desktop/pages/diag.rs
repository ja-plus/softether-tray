use cpui::{IconName, Style, Ui};

use crate::desktop::app::TrayApp;
use crate::desktop::model;
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

impl TrayApp {
    pub(super) fn page_diag(&mut self, ui: &mut Ui<'_>) {
        let mut start = false;
        widgets::page_header(ui, t("diag.title"), |ui| {
            widgets::info_icon(ui, t("diag.subtitle"));
        });

        let auto_target = self.diag_auto_target.clone();
        let iface = self.overview.as_ref().and_then(|o| o.iface.clone());
        let ipv4 = self.overview.as_ref().and_then(|o| o.iface_ipv4.clone());
        let mtu = self.overview.as_ref().and_then(|o| o.iface_mtu);
        let effective_target = if !self.diag_target.trim().is_empty() {
            self.diag_target.trim().to_owned()
        } else {
            auto_target.clone()
        };
        let placeholder = if auto_target.is_empty() {
            t("diag.targetPlaceholder").to_owned()
        } else {
            fmt("diag.autoTarget", &[("target", &auto_target)])
        };

        widgets::card(ui).children(|ui| {
            ui.row().w_fill().gap(12).items_end().children(|ui| {
                ui.field(t("diag.target")).children(|ui| {
                    ui.text_input(&mut self.diag_target)
                        .placeholder(&placeholder)
                        .w_fill();
                });
                ui.field(t("diag.count")).children(|ui| {
                    ui.number_input(&mut self.diag_count, 1..=100).w(110);
                });
                let running = self.diag_running;
                let disabled = running || effective_target.is_empty();
                let button = ui
                    .button(if running { t("diag.running") } else { t("diag.start") })
                    .primary()
                    .icon(IconName::Play)
                    .disabled(disabled)
                    .loading(running);
                if button.clicked() {
                    start = true;
                }
            });
            let current = match (&iface, &ipv4, mtu) {
                (Some(iface), ip, mtu) => {
                    let mtu_text = mtu.map(|m| m.to_string()).unwrap_or_else(|| "—".into());
                    fmt(
                        "diag.currentVia",
                        &[
                            ("iface", iface),
                            ("ip", ip.as_deref().unwrap_or(t("common.noIp"))),
                            ("mtu", &mtu_text),
                        ],
                    )
                }
                _ => t("diag.noTunnel").to_owned(),
            };
            ui.text(current).text_sm().muted();
            if let Some(error) = self.diag_error.clone() {
                ui.alert(error).danger();
            }
        });

        let results = self.diag_results.clone();
        widgets::card(ui).children(|ui| {
            ui.row().w_fill().justify_between().items_center().children(|ui| {
                ui.text(t("diag.recent")).font_medium();
                ui.text(fmt(
                    "diag.countLabel",
                    &[("n", &results.len().to_string())],
                ))
                .text_sm()
                .muted();
            });
            if results.is_empty() {
                widgets::centered_empty(
                    ui,
                    IconName::Timer,
                    t("diag.empty"),
                    t("diag.subtitle"),
                );
            } else {
                let header_style = Style::row()
                    .w_fill()
                    .gap(8)
                    .px(8)
                    .py(6)
                    .rounded(ui.theme().radius_sm)
                    .bg(ui.theme().muted);
                let theme = ui.theme();
                ui.container(header_style).children(|ui| {
                    let muted = theme.muted_foreground;
                    ui.text(t("diag.targetCol")).text_sm().text_color(muted).w(150);
                    ui.text(t("diag.qualityCol")).text_sm().text_color(muted).w(90);
                    ui.text(t("diag.lossCol")).text_sm().text_color(muted).w(55);
                    ui.text(t("diag.avgCol")).text_sm().text_color(muted).w(80);
                    ui.text(t("diag.minmaxCol")).text_sm().text_color(muted).w(105);
                    ui.text(t("diag.packetsCol")).text_sm().text_color(muted).w_fill();
                });
                for item in &results {
                    let (kind, text) = model::diag_quality(item);
                    ui.container(
                        Style::row()
                            .w_fill()
                            .gap(8)
                            .px(8)
                            .py(7)
                            .items_center()
                            .border(1, theme.border)
                            .rounded(theme.radius_sm),
                    )
                    .children(|ui| {
                        ui.text(&item.target).text_sm().mono().w(150).truncate();
                        ui.container(Style::row().w(90)).children(|ui| {
                            ui.badge(text).tone(widgets::tone_for(kind));
                        });
                        ui.text(format!("{:.0}%", item.loss_percent)).text_sm().w(55);
                        ui.text(match item.rtt_avg_ms {
                            Some(value) => format!("{value:.1} ms"),
                            None => "—".into(),
                        })
                        .text_sm()
                        .w(80);
                        ui.text(match (item.rtt_min_ms, item.rtt_max_ms) {
                            (Some(min), Some(max)) => format!("{min:.1} / {max:.1}"),
                            _ => "—".into(),
                        })
                        .text_sm()
                        .w(105);
                        ui.text(format!("{} / {}", item.received, item.sent))
                            .text_sm()
                            .w_fill();
                    });
                }
            }
        });

        widgets::card(ui).children(|ui| {
            ui.text(t("diag.tipsTitle")).font_medium();
            let rx = model::format_bytes(
                self.overview
                    .as_ref()
                    .and_then(|o| o.snapshot.as_ref().map(|s| s.rx_bytes as f64))
                    .unwrap_or(0.0),
            );
            let tx = model::format_bytes(
                self.overview
                    .as_ref()
                    .and_then(|o| o.snapshot.as_ref().map(|s| s.tx_bytes as f64))
                    .unwrap_or(0.0),
            );
            for tip in [
                t("diag.tip1").to_owned(),
                t("diag.tip2").to_owned(),
                t("diag.tip3").to_owned(),
                fmt("diag.tip4", &[("rx", &rx), ("tx", &tx)]),
            ] {
                ui.row().w_fill().gap(6).items_start().children(|ui| {
                    ui.text("•").text_sm().muted();
                    ui.text(tip).text_sm().muted();
                });
            }
        });

        if start {
            self.request_diag();
        }
    }
}
