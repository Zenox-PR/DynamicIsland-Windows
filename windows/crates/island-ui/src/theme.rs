//! Shared satin tokens. The accent follows the user preference.
use std::sync::atomic::{AtomicU32, Ordering};
pub const SURFACE: u32 = 0x1c1c1e;
pub const HOVER: u32 = 0x2c2c2e;
pub const PRESSED: u32 = 0x3a3a3c;
/// Selected part of a segmented control, above the grey of its track.
pub const SELECTED: u32 = 0x48484a;
pub const ACCENT: u32 = 0x0a84ff;
static CURRENT_ACCENT: AtomicU32 = AtomicU32::new(ACCENT);
/// Process-wide rendering preference, written by the UI thread only.
pub fn accent() -> u32 {
    CURRENT_ACCENT.load(Ordering::Relaxed)
}
pub fn set_accent(color: u32) {
    CURRENT_ACCENT.store(color & 0xffffff, Ordering::Relaxed);
}
/// A control: a rounded fill inside a one-pixel line.
pub fn button(
    pixels: &mut [u32],
    size: (i32, i32),
    rect: [f64; 4],
    radius: f64,
    line: u32,
    fill: u32,
    width: f64,
) {
    rounded(pixels, size, rect, radius, line);
    let [left, top, right, bottom] = rect;
    rounded(
        pixels,
        size,
        [left + width, top + width, right - width, bottom - width],
        radius - width,
        fill,
    );
}
pub fn rounded(pixels: &mut [u32], size: (i32, i32), rect: [f64; 4], radius: f64, color: u32) {
    let (w, h) = size;
    for y in (rect[1].floor() as i32).max(0)..(rect[3].ceil() as i32).min(h) {
        for x in (rect[0].floor() as i32).max(0)..(rect[2].ceil() as i32).min(w) {
            let coverage = (0.5
                - crate::distance(
                    x as f64 + 0.5 - rect[0],
                    y as f64 + 0.5 - rect[1],
                    rect[2] - rect[0],
                    rect[3] - rect[1],
                    radius,
                ))
            .clamp(0.0, 1.0);
            if coverage > 0.0 {
                let old = pixels[(y * w + x) as usize];
                let alpha =
                    (coverage * 255.0 + (old >> 24) as f64 * (1.0 - coverage)).round() as u32;
                pixels[(y * w + x) as usize] =
                    alpha << 24 | crate::mix(old & 0xffffff, color, coverage);
            }
        }
    }
}
