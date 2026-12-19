use cpui::{IconName, Style, Ui};

use crate::desktop::app::TrayApp;
use crate::desktop::model;
use crate::desktop::strings::{fmt, t};
use crate::desktop::widgets;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourcePick {
    Bundled,
    Detected,
    Custom,
}

impl TrayApp {
    pub(super) fn page_client(&mut self, ui: &mut Ui<'_>) {
        let mut service_action: Option<bool> = None;
        let mut rescan = false;
        let mut picked_source: Option<SourcePick> = None;
        let mut validate_custom = false;
        let source = model::source_from_str(self.settings.client_source.as_deref());
        let service_running = self
            .overview
            .as_ref()
            .map(|o| o.service_running)
            .unwrap_or(false);
        let service_busy = self.busy.as_deref() == Some("service");
        let source_pick = match source {
            softether_tray_lib::client_dir::ClientSource::Bundled => SourcePick::Bundled,
            softether_tray_lib::client_dir::ClientSource::Detected => SourcePick::Detected,
            softether_tray_lib::client_dir::ClientSource::Custom => SourcePick::Custom,
        };

        widgets::page_header(ui, t("client.title"), |ui| {
            widgets::info_icon(ui, fmt("client.intro", &[("cmd", "vpncmd")]));
            if service_running {
                if ui
                    .button(t("overview.stopService"))
                    .danger()
                    .icon(IconName::Power)
                    .loading(service_busy)
                    .disabled(self.busy.is_some())
                    .tooltip(t("overview.stopTooltip"))
                    .clicked()
                {
                    service_action = Some(false);
                }
            } else if ui
                .button(t("overview.startService"))
                .primary()
                .icon(IconName::Power)
                .loading(service_busy)
                .disabled(self.busy.is_some())
                .tooltip(t("overview.startTooltip"))
                .clicked()
            {
                service_action = Some(true);
            }
            if ui
                .button("")
                .icon(IconName::Refresh)
                .ghost()
                .icon_only()
                .loading(self.scanning)
                .disabled(self.scanning)
                .tooltip(if self.scanning {
                    t("client.scanning")
                } else {
                    t("client.rescan")
                })
                .clicked()
            {
                rescan = true;
            }
        });

        let bundled = self
            .candidates
            .iter()
            .find(|c| c.source == softether_tray_lib::client_dir::ClientSource::Bundled)
            .cloned();
        let detected: Vec<_> = self
            .candidates
            .iter()
            .filter(|c| {
                c.source == softether_tray_lib::client_dir::ClientSource::Detected
                    && bundled.as_ref().map(|b| b.dir.as_str()) != Some(c.dir.as_str())
            })
            .cloned()
            .collect();
        let usable_detected = detected.iter().filter(|c| c.usable).count();
        let custom_check = self.custom_check.clone();
        let scan_error = self.scan_error.clone();
        let scanning = self.scanning;
        let scanning_error = scan_error.clone();

        widgets::card(ui).children(|ui| {
            let options: [(SourcePick, &'static str, &'static str); 3] = [
                (
                    SourcePick::Bundled,
                    t("client.bundledTitle"),
                    t("client.bundledNote"),
                ),
                (
                    SourcePick::Detected,
                    t("client.detectedTitle"),
                    t("client.detectedNote"),
                ),
                (
                    SourcePick::Custom,
                    t("client.customTitle"),
                    t("client.customNote"),
                ),
            ];
            ui.grid(200).gap(8).children(|ui| {
                for (option, title, note) in options {
                    let selected = source_pick == option;
                    let clicked = widgets::selectable_card(ui, selected, |ui| {
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.container(
                                Style::row()
                                    .size(14, 14)
                                    .rounded(7)
                                    .border(
                                        1,
                                        if selected {
                                            ui.theme().accent
                                        } else {
                                            ui.theme().border_strong
                                        },
                                    )
                                    .bg(if selected {
                                        ui.theme().accent
                                    } else {
                                        ui.theme().surface
                                    })
                                    .items_center()
                                    .justify_center(),
                            )
                            .children(|ui| {
                                if selected {
                                    let ink = ui.theme().accent_foreground;
                                    ui.icon(IconName::Check).size(10).text_color(ink);
                                }
                            });
                            ui.text(title).font_medium();
                            if option == SourcePick::Bundled {
                                if let Some(b) = &bundled {
                                    if b.usable {
                                        ui.badge(format!(
                                            "v{}",
                                            b.version.clone().unwrap_or_else(|| "?".into())
                                        ))
                                        .success();
                                    } else if b.writable {
                                        ui.badge(t("client.missing")).danger();
                                    } else {
                                        ui.badge(t("client.readOnly")).warning();
                                    }
                                }
                            }
                            if option == SourcePick::Detected {
                                ui.badge(fmt(
                                    "client.foundCount",
                                    &[("n", &usable_detected.to_string())],
                                ));
                            }
                        });
                        ui.text(note).text_sm().muted();
                    });
                    if clicked {
                        picked_source = Some(option);
                    }
                }
            });

            match source {
                softether_tray_lib::client_dir::ClientSource::Bundled => {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .pl(10)
                            .gap(4)
                            .border(1, ui.theme().border),
                    )
                    .children(|ui| {
                        let dir = bundled
                            .as_ref()
                            .map(|b| b.dir.as_str())
                            .unwrap_or(softether_tray_lib::client_dir::BUNDLED_CLIENT_DIR);
                        ui.text(format!(
                            "{} {}",
                            t("client.pathLabel"),
                            dir
                        ))
                        .text_sm()
                        .mono()
                        .muted();
                        if let Some(version) = bundled.as_ref().and_then(|b| b.version.clone()) {
                            ui.text(format!(
                                "{} {}",
                                t("client.versionLabel"),
                                version
                            ))
                            .text_sm()
                            .muted();
                        }
                        ui.text(t("client.bundledBody")).text_sm().muted();
                    });
                }
                softether_tray_lib::client_dir::ClientSource::Detected => {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .pl(10)
                            .gap(6)
                            .border(1, ui.theme().border),
                    )
                    .children(|ui| {
                        let mut selected = self.settings.vpn_dir.clone().unwrap_or_default();
                        let select_options: Vec<(String, String)> = detected
                            .iter()
                            .map(|c| {
                                let label = if c.version.is_none() && c.usable {
                                    model::basename(&c.dir)
                                } else {
                                    model::candidate_label(c)
                                };
                                (c.dir.clone(), label)
                            })
                            .collect();
                        let mut change: Option<String> = None;
                        ui.field(t("client.installedClients")).children(|ui| {
                            if select_options.is_empty() {
                                ui.select(&mut selected, &select_options).w_fill();
                            } else if ui
                                .select(&mut selected, &select_options)
                                .w_fill()
                                .changed()
                            {
                                change = Some(selected.clone());
                            }
                        });
                        if scanning {
                            ui.text(t("client.scanningLocations")).text_sm().muted();
                        } else if let Some(error) = &scanning_error {
                            ui.alert(error).danger();
                        } else if detected.is_empty() {
                            ui.text(t("client.noOthersBody")).text_sm().muted();
                        } else {
                            for candidate in &detected {
                                let hint = format!(
                                    "{}{}{}",
                                    candidate.dir,
                                    candidate
                                        .version
                                        .as_ref()
                                        .map(|v| format!(" · v{v}"))
                                        .unwrap_or_default(),
                                    candidate
                                        .problem
                                        .as_ref()
                                        .map(|p| format!(" · {p}"))
                                        .unwrap_or_default()
                                );
                                ui.text(hint).text_sm().muted();
                            }
                        }
                        if let Some(dir) = change {
                            if !dir.is_empty() {
                                self.pick_detected_dir(&dir, "detected");
                            }
                        }
                    });
                }
                softether_tray_lib::client_dir::ClientSource::Custom => {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .pl(10)
                            .gap(6)
                            .border(1, ui.theme().border),
                    )
                    .children(|ui| {
                        ui.row().w_fill().gap(8).items_end().children(|ui| {
                            ui.field(t("client.customDirLabel")).children(|ui| {
                                let response = ui
                                    .text_input(&mut self.client_dir_input)
                                    .placeholder("/usr/local/vpnclient")
                                    .w_fill()
                                    .response();
                                if ui
                                    .key_pressed_on(&response, cpui::Key::Enter)
                                {
                                    validate_custom = true;
                                }
                                if response.changed() {
                                    let value = self.client_dir_input.trim().to_owned();
                                    self.edit_settings(|settings| {
                                        settings.vpn_dir = Some(value.clone());
                                    });
                                    self.custom_check = None;
                                }
                            });
                            if ui
                                .button(if self.custom_checking {
                                    t("client.validating")
                                } else {
                                    t("client.validate")
                                })
                                .icon(IconName::ShieldCheck)
                                .loading(self.custom_checking)
                                .disabled(
                                    self.custom_checking
                                        || self.client_dir_input.trim().is_empty(),
                                )
                                .clicked()
                            {
                                validate_custom = true;
                            }
                        });
                        if let Some(check) = &custom_check {
                            if check.usable {
                                let mut text = fmt(
                                    "client.usableVersion",
                                    &[(
                                        "version",
                                        check
                                            .version
                                            .as_deref()
                                            .unwrap_or(t("client.unknownVersion")),
                                    )],
                                );
                                if !check.writable {
                                    text.push_str(t("client.readonlyInline"));
                                }
                                ui.alert(text).success();
                            } else {
                                ui.alert(
                                    check
                                        .problem
                                        .clone()
                                        .unwrap_or_else(|| t("client.notAClient").to_owned()),
                                )
                                .danger();
                            }
                        }
                        ui.text(format!(
                            "{}vpnclient{}vpncmd{}hamcore.se2{}",
                            t("client.requiredBefore"),
                            t("client.requiredSep1"),
                            t("client.requiredSep2"),
                            t("client.requiredAfter")
                        ))
                        .text_sm()
                        .muted();
                    });
                }
            }

            let verdict = client_verdict(
                source,
                &self.settings,
                bundled.as_ref(),
                &detected,
                custom_check.as_ref(),
                &self.candidates,
            );
            let kind = verdict.0;
            let theme = ui.theme();
            let color = widgets::tone_color(&theme, kind);
            ui.container(
                Style::row()
                    .w_fill()
                    .p(10)
                    .gap(8)
                    .items_center()
                    .rounded(theme.radius)
                    .bg(color.alpha(0.12))
                    .border(1, color.alpha(0.35)),
            )
            .children(|ui| {
                ui.container(Style::row().size(6, 6).rounded(3).bg(color))
                    .children(|_| {});
                ui.text(&verdict.1).text_sm().text_color(color).w_fill();
            });
        });

        self.auto_status_bar(ui, "client.autoSaveHint");

        if let Some(start) = service_action {
            self.spawn_service(start);
        }
        if rescan {
            self.load_candidates(true);
        }
        if let Some(pick) = picked_source {
            match pick {
                SourcePick::Bundled => {
                    let dir = bundled.as_ref().map(|b| b.dir.clone());
                    self.edit_client_source_bundled(dir.as_deref());
                }
                SourcePick::Detected => {
                    if source != softether_tray_lib::client_dir::ClientSource::Detected {
                        let current_dir = self.settings.vpn_dir.clone();
                        let valid_current = current_dir
                            .as_deref()
                            .is_some_and(|dir| detected.iter().any(|c| c.dir == dir));
                        let effective_source = source;
                        if valid_current {
                            if let Some(dir) = current_dir {
                                if effective_source != softether_tray_lib::client_dir::ClientSource::Detected {
                                    self.pick_detected_dir(&dir, "detected");
                                }
                            }
                        } else {
                            self.custom_check = None;
                            self.edit_settings(|settings| {
                                settings.client_source = Some("detected".into());
                                settings.vpn_dir = None;
                            });
                        }
                    }
                }
                SourcePick::Custom => {
                    if source != softether_tray_lib::client_dir::ClientSource::Custom {
                        self.custom_check = None;
                        self.client_dir_input =
                            self.settings.vpn_dir.clone().unwrap_or_default();
                        self.edit_settings(|settings| {
                            settings.client_source = Some("custom".into());
                            if settings.vpn_dir.is_none() {
                                settings.vpn_dir = Some(String::new());
                            }
                        });
                    }
                }
            }
        }
        if validate_custom {
            self.spawn_validate_from_input();
        }
    }
}

fn client_verdict(
    source: softether_tray_lib::client_dir::ClientSource,
    settings: &softether_tray_lib::settings::Settings,
    bundled: Option<&softether_tray_lib::client_dir::ClientCandidate>,
    detected: &[softether_tray_lib::client_dir::ClientCandidate],
    custom_check: Option<&softether_tray_lib::client_dir::ClientCandidate>,
    candidates: &[softether_tray_lib::client_dir::ClientCandidate],
) -> (&'static str, String) {
    use softether_tray_lib::client_dir::ClientSource;
    if source == ClientSource::Bundled {
        let Some(b) = bundled else {
            return ("bad", t("client.bundledMissing").to_owned());
        };
        if !b.usable {
            return (
                "bad",
                fmt(
                    "client.bundledIncomplete",
                    &[("problem", b.problem.as_deref().unwrap_or(""))],
                ),
            );
        }
        return (
            "ok",
            fmt(
                "client.useBundled",
                &[
                    ("version", b.version.as_deref().unwrap_or("?")),
                    ("dir", &b.dir),
                ],
            ),
        );
    }
    let dir = settings.vpn_dir.as_deref().unwrap_or("").trim().to_owned();
    if dir.is_empty() {
        return (
            "warn",
            if source == ClientSource::Custom {
                t("client.fillPath").to_owned()
            } else {
                t("client.chooseDir").to_owned()
            },
        );
    }
    let target = candidates
        .iter()
        .find(|c| c.dir.trim_end_matches('/') == dir.trim_end_matches('/'))
        .or_else(|| detected.iter().find(|c| c.dir == dir))
        .or_else(|| {
            custom_check.filter(|c| c.dir.trim_end_matches('/') == dir.trim_end_matches('/'))
        });
    let Some(target) = target else {
        return ("warn", t("client.checkingDir").to_owned());
    };
    if !target.usable {
        return (
            "bad",
            fmt(
                "client.dirUnusable",
                &[(
                    "problem",
                    target.problem.as_deref().unwrap_or(t("client.filesIncomplete")),
                )],
            ),
        );
    }
    if !target.writable {
        return (
            "warn",
            fmt("client.readonlyDir", &[("dir", target.dir.as_str())]),
        );
    }
    (
        "ok",
        fmt(
            "client.usingDir",
            &[
                ("dir", target.dir.as_str()),
                ("version", target.version.as_deref().unwrap_or("?")),
            ],
        ),
    )
}
