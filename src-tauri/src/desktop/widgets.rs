//! Small shared visual pieces built from CPUI widgets.

use cpui::{
    Align, Color, ColorStop, Container, CursorIcon, FillRule, GradientShape, IconName, Path, Rect,
    Sizing, Style, Theme, Tone, Ui,
};

use super::strings::t;

pub fn page_header(
    ui: &mut Ui<'_>,
    title: impl std::fmt::Display,
    right: impl FnOnce(&mut Ui<'_>),
) {
    ui.flow()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(8)
        .children(|ui| {
            ui.heading(title);
            ui.flow().gap(8).items_center().children(right);
        });
}

pub fn subtitle(ui: &mut Ui<'_>, text: impl std::fmt::Display) {
    ui.text(text).text_sm().muted();
}

pub fn card<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .p(16)
            .gap(12)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .shadow(5, 1, t.shadow),
    )
}

pub fn plain_card<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .p(14)
            .gap(10)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg),
    )
}

pub fn muted_panel<'u, 'a>(ui: &'u mut Ui<'a>) -> Container<'u, 'a> {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .p(12)
            .gap(8)
            .bg(t.muted)
            .border(1, t.border)
            .rounded(t.radius),
    )
}

pub fn tone_for(kind: &str) -> Tone {
    match kind {
        "ok" => Tone::Success,
        "warn" => Tone::Warning,
        "bad" => Tone::Danger,
        _ => Tone::Neutral,
    }
}

pub fn tone_color(t: &Theme, kind: &str) -> Color {
    match kind {
        "ok" => t.success,
        "warn" => t.warning,
        "bad" => t.danger,
        _ => t.muted_foreground,
    }
}

pub fn selectable_card(
    ui: &mut Ui<'_>,
    selected: bool,
    children: impl FnOnce(&mut Ui<'_>),
) -> bool {
    let t = ui.theme();
    let style = Style::column()
        .w_fill()
        .p(12)
        .gap(4)
        .rounded(t.radius)
        .border(
            if selected { 1.5 } else { 1.0 },
            if selected { t.accent } else { t.border },
        )
        .bg(if selected {
            t.accent.alpha(0.09)
        } else {
            t.surface
        });
    let (_, response) = ui
        .container(style)
        .hover(move |s| {
            s.bg(if selected {
                t.accent.alpha(0.13)
            } else {
                t.muted
            })
        })
        .children_with_response(|ui| children(ui));
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
}

pub fn nav_button(
    ui: &mut Ui<'_>,
    icon: IconName,
    label: &str,
    active: bool,
    compact: bool,
    connected: Option<bool>,
) -> bool {
    let theme = ui.theme();
    let fg = if active {
        theme.accent
    } else {
        theme.foreground.mix(theme.muted_foreground, 0.55)
    };
    let mut style = Style::row()
        .w_fill()
        .items_center()
        .gap(7)
        .h(38)
        .rounded(theme.radius);
    style = if compact {
        style.justify_center()
    } else {
        style.px(10)
    };
    if active {
        style = style.bg(theme.accent.alpha(0.11));
    }
    let (_, response) = ui
        .container(style)
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(theme.foreground.alpha(0.06))
            }
        })
        .children_with_response(|ui| {
            ui.icon(icon).size(17).text_color(fg);
            if !compact {
                ui.text(label).text_color(fg);
                if let Some(online) = connected {
                    ui.spacer();
                    if online {
                        ui.badge(t("app.badge.connected")).success();
                    } else {
                        ui.badge(t("app.badge.offline"));
                    }
                }
            }
        });
    if compact {
        if let Some(online) = connected {
            let status = if online {
                t("status.connected")
            } else {
                t("status.disconnected")
            };
            ui.tooltip(&response, format!("{label} · {status}"));
        } else {
            ui.tooltip(&response, label);
        }
    }
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
}

pub fn info_icon(ui: &mut Ui<'_>, tip: impl std::fmt::Display) {
    let t = ui.theme();
    ui.icon(IconName::Info)
        .size(14)
        .text_color(t.muted_foreground)
        .tooltip(tip);
}

pub fn switch_row(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    description: Option<&str>,
    value: &mut bool,
) -> bool {
    let changed = std::cell::Cell::new(false);
    ui.row().w_fill().items_center().gap(12).children(|ui| {
        ui.column().gap(2).w_fill().children(|ui| {
            ui.text(label);
            if let Some(description) = description {
                ui.text(description).text_sm().muted();
            }
        });
        if ui.switch(value, "").changed() {
            changed.set(true);
        }
    });
    changed.get()
}

pub fn sparkline(ui: &mut Ui<'_>, values: Vec<f32>, color: Color) {
    let base = ui.theme().border;
    ui.canvas(Sizing::FILL, 48)
        .pointer_events_none()
        .paint(move |p| {
            let (w, h) = p.size();
            let base_y = h - 3.0;
            for y in [3.0, h / 2.0, base_y] {
                p.line((0.0, y), (w, y), 1.0, base.alpha(0.55));
            }
            if values.len() < 2 || w <= 6.0 {
                return;
            }
            let max = values.iter().copied().fold(1.0_f32, f32::max);
            let step = (w - 6.0) / (values.len() - 1) as f32;
            let mut area = Path::new();
            area.move_to(3.0, base_y);
            let mut previous = (3.0, base_y);
            for (index, value) in values.iter().enumerate() {
                let x = 3.0 + index as f32 * step;
                let y = base_y - (value / max) * (h - 6.0);
                area.line_to(x, y);
                if index > 0 {
                    p.line(previous, (x, y), 1.75, color);
                }
                previous = (x, y);
            }
            area.line_to(previous.0, base_y).close();
            p.fill_path_gradient(
                &area,
                FillRule::NonZero,
                GradientShape::Linear(180.0),
                &[
                    ColorStop::new(color.alpha(0.22), 0.0),
                    ColorStop::new(color.alpha(0.01), 1.0),
                ],
                Rect::new(0.0, 0.0, w, h),
            );
            p.circle(previous, 1.5, 2.5, color);
        });
}

pub fn centered_empty(ui: &mut Ui<'_>, icon: IconName, title: &str, description: &str) {
    ui.column()
        .w_fill()
        .p(18)
        .items_center()
        .gap(6)
        .children(|ui| {
            let color = ui.theme().accent;
            ui.container(
                Style::row()
                    .size(44, 44)
                    .rounded(22)
                    .bg(color.alpha(0.09))
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.icon(icon).size(22).text_color(color);
            });
            ui.text(title).font_medium().text_align(Align::Center);
            ui.text(description)
                .text_sm()
                .muted()
                .text_align(Align::Center);
        });
}
