//! Small shared visual pieces built from CPUI widgets.

use cpui::{Align, Color, Container, CursorIcon, IconName, Sizing, Style, Theme, Tone, Ui};

pub fn page_header(
    ui: &mut Ui<'_>,
    title: impl std::fmt::Display,
    right: impl FnOnce(&mut Ui<'_>),
) {
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(12)
        .children(|ui| {
            ui.heading(title);
            ui.row().gap(8).items_center().children(right);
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
            .shadow(10, 2, t.shadow),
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
        .hover(move |s| s.bg(if selected { t.accent.alpha(0.13) } else { t.muted }))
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
    style_name: &str,
    trailing: impl FnOnce(&mut Ui<'_>),
) -> bool {
    let t = ui.theme();
    let (active_bg, active_fg) = super::theme::nav_active(style_name, &t);
    let fg = if active { active_fg } else { t.muted_foreground };
    let bg = if active {
        active_bg
    } else {
        Color::hex(0).alpha(0.0)
    };
    let (_, response) = ui
        .container(
            Style::row()
                .w_fill()
                .items_center()
                .gap(8)
                .px(10)
                .py(8)
                .rounded(t.radius)
                .bg(bg),
        )
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(super::theme::nav_hover(&t))
            }
        })
        .children_with_response(|ui| {
            ui.icon(icon).size(15).text_color(fg);
            ui.text(label).text_color(fg);
            ui.spacer();
            trailing(ui);
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
}

pub fn caption_button(ui: &mut Ui<'_>, icon: IconName, close: bool, style_name: &str) -> bool {
    let t = ui.theme();
    let mac = style_name == "mac";
    let ink = if mac {
        if close {
            Color::hex(0x7a1010)
        } else {
            Color::hex(0x3a3a3c)
        }
    } else {
        t.foreground
    };
    let hover = if close {
        Color::hex(0xe5484d)
    } else if mac {
        Color::hex(0x000000).alpha(0.06)
    } else {
        t.foreground.alpha(0.08)
    };
    let base = if mac {
        if close {
            Color::hex(0xff5f57)
        } else if icon == IconName::WindowMaximize || icon == IconName::WindowRestore {
            Color::hex(0xfebc2e)
        } else {
            Color::hex(0x28c840)
        }
    } else {
        Color::hex(0).alpha(0.0)
    };
    let size = if mac { 12.0 } else { 28.0 };
    let (_, response) = ui
        .container(
            Style::row()
                .size(size, size)
                .rounded(6.0)
                .items_center()
                .justify_center()
                .bg(base),
        )
        .hover(move |s| s.bg(hover))
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(if mac { 8.0 } else { 13.0 })
                .text_color(if mac && close { Color::hex(0).alpha(0.0) } else { ink });
        });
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
    ui.row()
        .w_fill()
        .items_center()
        .gap(12)
        .children(|ui| {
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

pub fn sparkline(ui: &mut Ui<'_>, values: &[f32], color: Color) {
    let values = values.to_vec();
    let base = ui.theme().border_strong;
    ui.canvas(Sizing::FILL, 44)
        .pointer_events_none()
        .paint(move |p| {
            let (w, h) = p.size();
            let base_y = h - 2.0;
            // Dashed baseline.
            let mut x = 0.0;
            while x < w {
                p.line((x, base_y), ((x + 4.0).min(w), base_y), 1.0, base);
                x += 8.0;
            }
            if values.len() < 2 {
                return;
            }
            let max = values
                .iter()
                .copied()
                .fold(1.0_f32, f32::max)
                .max(1.0);
            let step = w / (values.len() - 1) as f32;
            let mut previous = None;
            for (index, value) in values.iter().enumerate() {
                let x = index as f32 * step;
                let y = base_y - (value / max) * (h - 6.0);
                if let Some((px, py)) = previous {
                    p.line((px, py), (x, y), 1.5, color);
                }
                previous = Some((x, y));
            }
        });
}

pub fn centered_empty(ui: &mut Ui<'_>, icon: IconName, title: &str, description: &str) {
    ui.column()
        .w_fill()
        .py(24)
        .items_center()
        .gap(6)
        .children(|ui| {
            let color = ui.theme().muted_foreground;
            ui.icon(icon).size(26).text_color(color);
            ui.text(title).font_medium();
            ui.text(description).text_sm().muted().text_align(Align::Center);
        });
}

