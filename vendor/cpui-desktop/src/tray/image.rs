//! The icon, drawn at the size a platform asks for.

use cpui::Bitmap;

/// `bitmap` fitted into a `size` × `size` square, centered, as straight RGBA. Each pixel averages
/// the part of the bitmap it covers, weighted by alpha, so that an icon made smaller keeps its
/// edges soft and its colors from bleeding into the transparent pixels around them.
pub(crate) fn scaled(bitmap: &Bitmap, size: u32) -> Vec<u8> {
    let (width, height) = bitmap.size();
    let mut out = vec![0_u8; size as usize * size as usize * 4];
    if width == 0 || height == 0 || size == 0 {
        return out;
    }
    let source = bitmap.rgba();
    let ratio = f64::from(size) / f64::from(width.max(height));
    let (fit_w, fit_h) = (
        ((f64::from(width) * ratio).round() as u32).clamp(1, size),
        ((f64::from(height) * ratio).round() as u32).clamp(1, size),
    );
    let (left, top) = ((size - fit_w) / 2, (size - fit_h) / 2);
    for y in 0..fit_h {
        let (y0, y1) = span(y, fit_h, height);
        for x in 0..fit_w {
            let (x0, x1) = span(x, fit_w, width);
            let mut sum = [0.0_f64; 4];
            let mut total = 0.0;
            for sy in rows(y0, y1, height) {
                let wy = overlap(f64::from(sy), y0, y1);
                for sx in rows(x0, x1, width) {
                    let weight = wy * overlap(f64::from(sx), x0, x1);
                    let at = (sy as usize * width as usize + sx as usize) * 4;
                    let alpha = f64::from(source[at + 3]) / 255.0;
                    for channel in 0..3 {
                        sum[channel] += f64::from(source[at + channel]) * alpha * weight;
                    }
                    sum[3] += alpha * weight;
                    total += weight;
                }
            }
            let at = ((top + y) as usize * size as usize + (left + x) as usize) * 4;
            if sum[3] > 0.0 {
                for channel in 0..3 {
                    out[at + channel] = (sum[channel] / sum[3]).round().clamp(0.0, 255.0) as u8;
                }
                out[at + 3] = (sum[3] / total * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Where in the source, from 0 to `source`, the pixel `index` of `count` begins and ends.
fn span(index: u32, count: u32, source: u32) -> (f64, f64) {
    let scale = f64::from(source) / f64::from(count);
    (f64::from(index) * scale, f64::from(index + 1) * scale)
}

/// How much of the source pixel `at` lies inside `from..to`.
fn overlap(at: f64, from: f64, to: f64) -> f64 {
    (to.min(at + 1.0) - from.max(at)).max(0.0)
}

/// The whole source pixels that `from..to` touches.
fn rows(from: f64, to: f64, source: u32) -> std::ops::Range<u32> {
    (from.floor() as u32)..(to.ceil() as u32).min(source)
}
