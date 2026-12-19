//! CPUI themes for the three interface styles, plus the application icon.

use cpui::{Bitmap, Color, Theme};

// Use the canonical 512px artwork everywhere. The smaller legacy assets were
// generated from a different placeholder and some desktop environments kept
// selecting that cached image for the application window.
const ICON_PNG: &[u8] = include_bytes!("../../icons/icon.png");
const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../icons/icon.png");

pub fn icon_bitmap() -> Bitmap {
    Bitmap::from_png(ICON_PNG).unwrap_or_else(|_| fallback_icon())
}

pub fn window_icon() -> Bitmap {
    Bitmap::from_png(WINDOW_ICON_PNG).unwrap_or_else(|_| icon_bitmap())
}

pub fn titlebar_icon() -> Bitmap {
    Bitmap::from_png(ICON_PNG).unwrap_or_else(|_| fallback_icon())
}

fn fallback_icon() -> Bitmap {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let dx = x as i32 - 16;
            let dy = y as i32 - 16;
            if dx * dx + dy * dy <= 14 * 14 {
                rgba.extend([0x2a, 0x2a, 0x2a, 0xff]);
            } else {
                rgba.extend([0, 0, 0, 0]);
            }
        }
    }
    Bitmap::from_rgba(32, 32, rgba).expect("32x32 icon")
}

pub fn theme(style: &str) -> Theme {
    match normalize_style(style) {
        "deepin" => deepin(),
        "mac" => mac(),
        _ => win11(),
    }
}

pub fn normalize_style(value: &str) -> &'static str {
    match value {
        "deepin" => "deepin",
        "mac" => "mac",
        _ => "win11",
    }
}

fn win11() -> Theme {
    let base = Theme::light()
        .with_accent(Color::hex(0x0067c0))
        .with_radius(8.0)
        .with_font_size(14.0);
    Theme {
        background: Color::hex(0xf7f9fc),
        foreground: Color::hex(0x1b1b1b),
        surface: Color::hex(0xffffff),
        muted: Color::hex(0xf1f4f8),
        muted_foreground: Color::hex(0x5c5c5c),
        border: Color::hex(0xe1e7ef),
        border_strong: Color::hex(0xc8c8c8),
        secondary: Color::hex(0xe8eef7),
        success: Color::hex(0x0f7b0f),
        warning: Color::hex(0x9d5d00),
        danger: Color::hex(0xc42b1c),
        accent_foreground: Color::hex(0xffffff),
        ..base
    }
}

fn deepin() -> Theme {
    let base = Theme::light().with_accent(Color::hex(0x2b79ff)).with_radius(9.0);
    Theme {
        background: Color::hex(0xf0f3f8),
        foreground: Color::hex(0x1a2233),
        surface: Color::hex(0xffffff),
        muted: Color::hex(0xf4f7fb),
        muted_foreground: Color::hex(0x5f6b7a),
        border: Color::hex(0xe3e8ef),
        border_strong: Color::hex(0xc9d2de),
        secondary: Color::hex(0xe9eef6),
        radius_sm: 7.0,
        radius: 10.0,
        radius_lg: 16.0,
        control_height: 34.0,
        success: Color::hex(0x16a34a),
        warning: Color::hex(0xd97706),
        danger: Color::hex(0xe5484d),
        accent_foreground: Color::hex(0xffffff),
        ..base
    }
}

fn mac() -> Theme {
    let base = Theme::light().with_accent(Color::hex(0x007aff)).with_radius(7.0);
    Theme {
        background: Color::hex(0xf5f5f7),
        foreground: Color::hex(0x1d1d1f),
        surface: Color::hex(0xffffff),
        muted: Color::hex(0xeceef1),
        muted_foreground: Color::hex(0x6e6e73),
        border: Color::hex(0xe1e2e6),
        border_strong: Color::hex(0xc4c6cc),
        secondary: Color::hex(0xe6e7eb),
        radius_sm: 5.0,
        radius: 7.0,
        radius_lg: 11.0,
        success: Color::hex(0x28a745),
        warning: Color::hex(0xc77700),
        danger: Color::hex(0xe5484d),
        ..base
    }
}

pub fn sidebar_bg(style: &str, t: &Theme) -> Color {
    match normalize_style(style) {
        "deepin" => t.muted,
        "mac" => Color::hex(0xeceef1),
        _ => t.surface,
    }
}

pub fn titlebar_bg(style: &str, t: &Theme) -> Color {
    match normalize_style(style) {
        "deepin" => t.surface,
        "mac" => Color::hex(0xe5e6ea),
        _ => t.surface,
    }
}

pub fn nav_active(style: &str, t: &Theme) -> (Color, Color) {
    match normalize_style(style) {
        "deepin" => (t.accent, t.accent_foreground),
        "mac" => (Color::hex(0x007aff).alpha(0.14), t.accent),
        _ => (t.accent.alpha(0.11), t.accent),
    }
}

pub fn nav_hover(t: &Theme) -> Color {
    t.foreground.alpha(0.06)
}

