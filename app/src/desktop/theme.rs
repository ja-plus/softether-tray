//! Application icons for the CPUI desktop app.

use cpui::{Bitmap};

const ICON_PNG: &[u8] = include_bytes!("../../icons/32x32.png");
const APP_ICON_PNG: &[u8] = include_bytes!("../../icons/128x128.png");
const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../icons/128x128.png");

pub fn icon_bitmap() -> Bitmap {
    Bitmap::from_png(ICON_PNG).unwrap_or_else(|_| fallback_icon())
}

/// High-resolution bitmap for in-app use: the 32 px tray bitmap turns soft
/// when the sidebar draws it at 48 px on 1.5x displays.
pub fn app_icon_bitmap() -> Bitmap {
    Bitmap::from_png(APP_ICON_PNG).unwrap_or_else(|_| icon_bitmap())
}

pub fn window_icon() -> Bitmap {
    Bitmap::from_png(WINDOW_ICON_PNG).unwrap_or_else(|_| icon_bitmap())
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
