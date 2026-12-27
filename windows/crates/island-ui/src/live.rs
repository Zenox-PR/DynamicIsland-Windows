//! Raster pieces shared by the resting compact island and the full-screen player.
use crate::{distance, mix};
use island_core::media::Artwork;

/// Cover in a rounded rectangle given in pixels, centre-cropped to its shape. Several
/// bilinear samples per pixel when shrinking; a sharper cubic filter when enlarging.
pub fn thumbnail(
    pixels: &mut [u32],
    size: (i32, i32),
    rect: [f64; 4],
    radius: f64,
    art: &Artwork,
    opacity: f64,
) {
    if !art.valid() {
        return;
    }
    let [left, top, right, bottom] = rect;
    let (width, height) = (right - left, bottom - top);
    let (source_width, source_height) = (f64::from(art.width), f64::from(art.height));
    let crop = if source_width / source_height > width / height {
        [source_height * width / height, source_height]
    } else {
        [source_width, source_width * height / width]
    };
    let origin = [
        (source_width - crop[0]) / 2.0,
        (source_height - crop[1]) / 2.0,
    ];
    let enlarging = crop[0] < width;
    let samples = ((crop[0] / width).ceil() as u32).clamp(1, 8);
    let step = 1.0 / f64::from(samples);
    for y in (top.floor() as i32).max(0)..(bottom.ceil() as i32).min(size.1) {
        for x in (left.floor() as i32).max(0)..(right.ceil() as i32).min(size.0) {
            let (dx, dy) = (f64::from(x) + 0.5 - left, f64::from(y) + 0.5 - top);
            let coverage =
                (0.5 - distance(dx, dy, width, height, radius)).clamp(0.0, 1.0) * opacity;
            if coverage <= 0.0 {
                continue;
            }
            let index = (y * size.0 + x) as usize;
            let under = pixels[index] & 0x00ff_ffff;
            let mut sum = [0.0; 4];
            for sy in 0..samples {
                for sx in 0..samples {
                    let u = origin[0] + (dx - 0.5 + (f64::from(sx) + 0.5) * step) / width * crop[0]
                        - 0.5;
                    let v = origin[1]
                        + (dy - 0.5 + (f64::from(sy) + 0.5) * step) / height * crop[1]
                        - 0.5;
                    let colour = if enlarging {
                        bicubic(art, u, v)
                    } else {
                        bilinear(art, u, v)
                    };
                    for (total, value) in sum.iter_mut().zip(colour) {
                        *total += value;
                    }
                }
            }
            let [b, g, r, a] = sum.map(|total| total / f64::from(samples * samples));
            // The source is premultiplied: what it does not cover keeps the background.
            let keep = 1.0 - a / 255.0;
            let channel = |value: f64, shift: u32| {
                let mixed = value + f64::from((under >> shift) & 255) * keep;
                (mixed.round().clamp(0.0, 255.0) as u32) << shift
            };
            let colour = channel(r, 16) | channel(g, 8) | channel(b, 0);
            pixels[index] = 0xff000000 | mix(under, colour, coverage);
        }
    }
}

/// Size of the large cover, in pixels of a 1080-line screen, within a box of `side`. A wide
/// video thumbnail keeps its shape, and a tiny one is not blown up without limit.
pub fn large_cover(art: &Artwork, side: f64) -> (f64, f64) {
    if !art.valid() {
        return (side, side);
    }
    let shape = (f64::from(art.width) / f64::from(art.height)).clamp(0.5, 16.0 / 9.0);
    let room = if shape > 1.0 { side * 1.4 } else { side };
    let long = room.min(f64::from(art.width.max(art.height)) * 3.5);
    if shape > 1.0 {
        (long, long / shape)
    } else {
        (long * shape, long)
    }
}

/// Catmull-Rom: keeps edges noticeably crisper than bilinear when an image is enlarged.
fn bicubic(art: &Artwork, u: f64, v: f64) -> [f64; 4] {
    let weights = |t: f64| {
        [
            (-t * t * t + 2.0 * t * t - t) / 2.0,
            (3.0 * t * t * t - 5.0 * t * t + 2.0) / 2.0,
            (-3.0 * t * t * t + 4.0 * t * t + t) / 2.0,
            (t * t * t - t * t) / 2.0,
        ]
    };
    let (x, y) = (u.floor(), v.floor());
    let (across, down) = (weights(u - x), weights(v - y));
    let inside = |position: f64, size: u32| position.clamp(0.0, f64::from(size - 1)) as u32;
    let mut sum = [0.0; 4];
    for (dy, wy) in down.into_iter().enumerate() {
        let row = inside(y + dy as f64 - 1.0, art.height) * art.width;
        for (dx, wx) in across.into_iter().enumerate() {
            let at = (row + inside(x + dx as f64 - 1.0, art.width)) as usize * 4;
            for (total, channel) in sum.iter_mut().zip(&art.bgra[at..at + 4]) {
                *total += f64::from(*channel) * wx * wy;
            }
        }
    }
    // The filter overshoots: stay within a valid premultiplied colour.
    let alpha = sum[3].clamp(0.0, 255.0);
    [
        sum[0].clamp(0.0, alpha),
        sum[1].clamp(0.0, alpha),
        sum[2].clamp(0.0, alpha),
        alpha,
    ]
}

/// BGRA at a fractional position, clamped to the image.
fn bilinear(art: &Artwork, u: f64, v: f64) -> [f64; 4] {
    let (u, v) = (
        u.clamp(0.0, f64::from(art.width - 1)),
        v.clamp(0.0, f64::from(art.height - 1)),
    );
    let (x, y) = (u as u32, v as u32);
    let (next_x, next_y) = ((x + 1).min(art.width - 1), (y + 1).min(art.height - 1));
    let (fx, fy) = (u - f64::from(x), v - f64::from(y));
    let at = |x: u32, y: u32, channel: usize| {
        f64::from(art.bgra[(y * art.width + x) as usize * 4 + channel])
    };
    [0, 1, 2, 3].map(|c| {
        let top = at(x, y, c) * (1.0 - fx) + at(next_x, y, c) * fx;
        let low = at(x, next_y, c) * (1.0 - fx) + at(next_x, next_y, c) * fx;
        top * (1.0 - fy) + low * fy
    })
}

/// Mean colour of a cover, used to tint what surrounds it.
pub fn average(art: &Artwork) -> u32 {
    if !art.valid() {
        return 0x2a2c33;
    }
    let mut sum = [0u64; 3];
    for pixel in art.bgra.as_chunks::<4>().0 {
        for (total, value) in sum.iter_mut().zip(pixel) {
            *total += u64::from(*value);
        }
    }
    let count = u64::from(art.width * art.height);
    let [b, g, r] = sum.map(|total| (total / count) as u32);
    r << 16 | g << 8 | b
}

/// Columns of the colour grid the backdrop is blown up from.
const GRID: usize = 24;

/// Full-screen backdrop made from the cover: its own colours, blown up, blurred, a little
/// richer and dark enough for white text. Where a colour sits follows the cover.
pub fn backdrop(pixels: &mut [u32], size: (i32, i32), art: &Artwork) {
    let (width, height) = (size.0.max(0) as usize, size.1.max(0) as usize);
    if !art.valid() || width == 0 || height == 0 || pixels.len() < width * height {
        return;
    }
    let rows = (GRID * height / width).clamp(8, GRID * 2);
    let grid = colours(art, rows, width as f64 / height as f64);
    // Separable cubic spline: smooth everywhere, and cheap even on a large screen.
    let weights = |position: f64, count: usize| {
        let cell = position.floor();
        let t = position - cell;
        let w = [
            (1.0 - t).powi(3) / 6.0,
            (3.0 * t.powi(3) - 6.0 * t * t + 4.0) / 6.0,
            (-3.0 * t.powi(3) + 3.0 * t * t + 3.0 * t + 1.0) / 6.0,
            t.powi(3) / 6.0,
        ];
        let at = [-1, 0, 1, 2].map(|d| (cell as isize + d).clamp(0, count as isize - 1) as usize);
        (at, w)
    };
    let columns: Vec<_> = (0..width)
        .map(|x| weights((x as f64 + 0.5) / width as f64 * GRID as f64 - 0.5, GRID))
        .collect();
    let mut wide = vec![[0.0f64; 3]; width * rows];
    for (row, line) in wide.chunks_mut(width).enumerate() {
        for (value, (at, w)) in line.iter_mut().zip(&columns) {
            for (x, weight) in at.iter().zip(w) {
                for (total, c) in value.iter_mut().zip(grid[row * GRID + x]) {
                    *total += c * weight;
                }
            }
        }
    }
    // Ordered noise, or the slow dark gradients would show bands.
    const NOISE: [f64; 16] = [
        0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.,
    ];
    for (y, line) in pixels.chunks_mut(width).take(height).enumerate() {
        let depth = (y as f64 + 0.5) / height as f64;
        // A little darker behind the clock, much darker at the bottom.
        let shade = if depth < 0.35 {
            0.82 + 0.18 * smooth(depth / 0.35)
        } else {
            1.0 - 0.45 * smooth((depth - 0.35) / 0.65)
        };
        let (at, w) = weights(depth * rows as f64 - 0.5, rows);
        for (x, pixel) in line.iter_mut().enumerate() {
            let noise = NOISE[(y % 4) * 4 + x % 4] / 16.0 - 0.47;
            let mut value = [0.0; 3];
            for (row, weight) in at.iter().zip(w) {
                for (total, c) in value.iter_mut().zip(wide[row * width + x]) {
                    *total += c * weight;
                }
            }
            let [r, g, b] = value.map(|c| (c * shade + noise).round().clamp(0.0, 255.0) as u32);
            *pixel = 0xff000000 | r << 16 | g << 8 | b;
        }
    }
}

/// The grid of red, green and blue values: area averages of the centre crop that has the
/// shape of the screen, blurred, then toned.
fn colours(art: &Artwork, rows: usize, shape: f64) -> Vec<[f64; 3]> {
    let (w, h) = (f64::from(art.width), f64::from(art.height));
    let crop = if w / h > shape {
        (h * shape, h)
    } else {
        (w, w / shape)
    };
    let span = |cell: usize, count: usize, full: f64, part: f64, limit: u32| {
        let start = (full - part) / 2.0 + part * cell as f64 / count as f64;
        let from = (start as u32).min(limit - 1);
        let to = ((start + part / count as f64).ceil() as u32).clamp(from + 1, limit);
        from..to
    };
    let mut grid = vec![[0.0; 3]; GRID * rows];
    for (index, cell) in grid.iter_mut().enumerate() {
        let mut sum = [0u64; 3];
        let mut count = 0;
        for y in span(index / GRID, rows, h, crop.1, art.height) {
            for x in span(index % GRID, GRID, w, crop.0, art.width) {
                let at = (y * art.width + x) as usize * 4;
                for (total, channel) in sum.iter_mut().zip([2, 1, 0]) {
                    *total += u64::from(art.bgra[at + channel]);
                }
                count += 1;
            }
        }
        *cell = sum.map(|total| total as f64 / f64::from(count));
    }
    for _ in 0..7 {
        let previous = grid.clone();
        for (index, cell) in grid.iter_mut().enumerate() {
            let (x, y) = ((index % GRID) as isize, (index / GRID) as isize);
            let mut sum = [0.0; 3];
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let x = (x + dx).clamp(0, GRID as isize - 1) as usize;
                    let y = (y + dy).clamp(0, rows as isize - 1) as usize;
                    for (total, c) in sum.iter_mut().zip(previous[y * GRID + x]) {
                        *total += c / 9.0;
                    }
                }
            }
            *cell = sum;
        }
    }
    for cell in &mut grid {
        let luma = |c: &[f64; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let grey = luma(cell);
        *cell = cell.map(|c| (grey + (c - grey) * 1.35).clamp(0.0, 255.0));
        // Never brighter than this: white titles stay readable on a white cover.
        let scale = (108.0 / luma(cell).max(1.0)).min(0.8);
        *cell = cell.map(|c| c * scale);
    }
    grid
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Soft shadow under a rounded rectangle, falling slightly downwards. Drawn before it.
pub fn shadow(
    pixels: &mut [u32],
    size: (i32, i32),
    rect: [f64; 4],
    radius: f64,
    spread: f64,
    strength: f64,
) {
    let [left, top, right, bottom] = rect;
    let drop = spread * 0.35;
    let (top, bottom) = (top + drop, bottom + drop);
    for y in ((top - spread).floor() as i32).max(0)..((bottom + spread).ceil() as i32).min(size.1) {
        for x in
            ((left - spread).floor() as i32).max(0)..((right + spread).ceil() as i32).min(size.0)
        {
            let away = distance(
                f64::from(x) + 0.5 - left,
                f64::from(y) + 0.5 - top,
                right - left,
                bottom - top,
                radius,
            );
            let amount = strength * (1.0 - smooth((away + spread * 0.5) / (spread * 1.5)));
            if amount > 0.0 {
                let index = (y * size.0 + x) as usize;
                let under = pixels[index];
                pixels[index] = under & 0xff00_0000 | mix(under & 0x00ff_ffff, 0, amount);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumbnail_stays_in_its_square_and_crops_the_centre() {
        let mut pixels = vec![0xff000000; 100];
        // Blue, red, blue bands: the square crop keeps the red middle only.
        let row: Vec<u8> = (0..9)
            .flat_map(|x| {
                if (3..6).contains(&x) {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                }
            })
            .collect();
        let art = Artwork {
            width: 9,
            height: 3,
            bgra: row.repeat(3),
        };
        thumbnail(&mut pixels, (10, 10), [2.0, 2.0, 8.0, 8.0], 0.0, &art, 1.0);
        assert_eq!(average(&art), 0x0055_00aa);
        assert_eq!(pixels[5 * 10 + 5], 0xffff0000);
        assert_eq!(pixels[0], 0xff000000);
        assert_eq!(pixels[8 * 10 + 8], 0xff000000);
    }

    #[test]
    fn a_wide_thumbnail_is_shown_whole_and_not_blown_up_without_limit() {
        let art = |width: u32, height: u32| Artwork {
            width,
            height,
            bgra: vec![255; (width * height * 4) as usize],
        };
        // What a web browser hands to Windows.
        let (width, height) = large_cover(&art(150, 84), 500.0);
        assert!((width - 525.0).abs() < 1.0 && (height - 295.0).abs() < 1.0);
        assert_eq!(large_cover(&art(600, 600), 500.0), (500.0, 500.0));
        assert_eq!(large_cover(&art(100, 100), 500.0), (350.0, 350.0));
        // The whole width is drawn: the red edges of a wide source are still there.
        let row: Vec<u8> = (0..16)
            .flat_map(|x| {
                if !(2..14).contains(&x) {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                }
            })
            .collect();
        let wide = Artwork {
            width: 16,
            height: 9,
            bgra: row.repeat(9),
        };
        let mut pixels = vec![0xff000000; 64 * 36];
        thumbnail(
            &mut pixels,
            (64, 36),
            [0.0, 0.0, 64.0, 36.0],
            0.0,
            &wide,
            1.0,
        );
        assert_eq!(pixels[18 * 64 + 1], 0xffff0000);
        assert_eq!(pixels[18 * 64 + 62], 0xffff0000);
        assert_eq!(pixels[18 * 64 + 32], 0xff0000ff);
    }

    #[test]
    fn the_backdrop_follows_the_cover_and_keeps_white_text_readable() {
        let luma = |p: u32| {
            let c = |shift: u32| f64::from((p >> shift) & 255);
            0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0)
        };
        let size = (160, 90);
        let mut pixels = vec![0; 160 * 90];
        // Red on the left, blue on the right.
        let row: Vec<u8> = (0..8)
            .flat_map(|x| {
                if x < 4 {
                    [30, 30, 220, 255]
                } else {
                    [220, 30, 30, 255]
                }
            })
            .collect();
        let art = Artwork {
            width: 8,
            height: 8,
            bgra: row.repeat(8),
        };
        backdrop(&mut pixels, size, &art);
        assert!(pixels.iter().all(|p| p >> 24 == 255), "opaque everywhere");
        let at = |x: usize, y: usize| pixels[y * 160 + x];
        assert!((at(5, 30) >> 16 & 255) > (at(5, 30) & 255) * 2);
        assert!((at(154, 30) & 255) > (at(154, 30) >> 16 & 255) * 2);
        assert!(luma(at(80, 88)) < luma(at(80, 35)), "darker at the bottom");

        let white = Artwork {
            width: 4,
            height: 4,
            bgra: vec![255; 64],
        };
        backdrop(&mut pixels, size, &white);
        assert!(pixels.iter().all(|&p| luma(p) <= 110.0));
    }

    #[test]
    fn the_shadow_falls_downwards_and_fades_out() {
        let mut pixels = vec![0xff808080; 100 * 100];
        shadow(
            &mut pixels,
            (100, 100),
            [30.0, 30.0, 70.0, 70.0],
            4.0,
            12.0,
            0.5,
        );
        let grey = |x: usize, y: usize| pixels[y * 100 + x] & 255;
        assert!(grey(50, 76) < grey(50, 24), "stronger below than above");
        assert_eq!(grey(5, 5), 0x80);
    }
}
