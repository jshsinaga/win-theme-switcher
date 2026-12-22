//! Tray icons drawn in code: a sun for Light mode, a crescent moon for Dark mode.
//!
//! Icons are rasterised once per theme with 4x4 supersampling so edges stay smooth at 32 px.

use std::num::NonZeroU32;

use rune::TrayIcon;

use crate::theme::Theme;

/// Rendered square size in pixels. Windows scales this down to the notification-area size.
pub const SIZE: u32 = 32;
const SUPERSAMPLE: u32 = 4;

/// Tray icon for `theme`.
pub fn tray_icon(theme: Theme) -> TrayIcon {
    TrayIcon::rgba(SIZE, SIZE, pixels(theme))
}

/// Straight-alpha RGBA pixels for `theme`, row-major from the top-left.
pub fn pixels(theme: Theme) -> Vec<u8> {
    match theme {
        Theme::Light => render(sun_inside, SIZE),
        Theme::Dark => render(moon_inside, SIZE),
    }
}

type Color = [u8; 3];

/// Accumulates supersampled samples and converts them to straight-alpha RGBA.
fn render(inside: impl Fn(f32, f32) -> Option<Color>, size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let step = 1.0 / SUPERSAMPLE as f32;
    let samples = SUPERSAMPLE * SUPERSAMPLE;
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0u32; 4];
            for sy in 0..SUPERSAMPLE {
                for sx in 0..SUPERSAMPLE {
                    let px = x as f32 + (sx as f32 + 0.5) * step;
                    let py = y as f32 + (sy as f32 + 0.5) * step;
                    if let Some([r, g, b]) = inside(px, py) {
                        sum[0] += u32::from(r);
                        sum[1] += u32::from(g);
                        sum[2] += u32::from(b);
                        sum[3] += 1;
                    }
                }
            }
            if let Some(covered) = NonZeroU32::new(sum[3]) {
                let n = covered.get();
                // Average colour over covered samples only, alpha over all samples.
                let r = (sum[0] / n) as u8;
                let g = (sum[1] / n) as u8;
                let b = (sum[2] / n) as u8;
                let a = ((n * 255 + samples / 2) / samples) as u8;
                out.extend_from_slice(&[r, g, b, a]);
            } else {
                out.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    out
}

// --- Sun -------------------------------------------------------------------------------------

const SUN_FILL: Color = [246, 168, 36];
const SUN_OUTLINE: Color = [150, 82, 10];
const SUN_RAYS: Color = [246, 168, 36];
const SUN_CENTER: (f32, f32) = (16.0, 16.0);
const SUN_DISC_RADIUS: f32 = 5.8;
const SUN_RAY_START: f32 = 8.8;
const SUN_RAY_END: f32 = 12.4;
const SUN_RAY_HALF_WIDTH: f32 = 1.55;
const OUTLINE: f32 = 1.15;

fn sun_inside(x: f32, y: f32) -> Option<Color> {
    let disc = distance(x, y, SUN_CENTER.0, SUN_CENTER.1) - SUN_DISC_RADIUS;
    if disc <= 0.0 {
        return Some(if disc <= -OUTLINE {
            SUN_FILL
        } else {
            SUN_OUTLINE
        });
    }
    for ray in 0..8 {
        let angle = std::f32::consts::FRAC_PI_4 * ray as f32;
        let (dx, dy) = (angle.cos(), angle.sin());
        let from = (
            SUN_CENTER.0 + dx * SUN_RAY_START,
            SUN_CENTER.1 + dy * SUN_RAY_START,
        );
        let to = (
            SUN_CENTER.0 + dx * SUN_RAY_END,
            SUN_CENTER.1 + dy * SUN_RAY_END,
        );
        if distance_to_segment(x, y, from, to) <= SUN_RAY_HALF_WIDTH {
            return Some(SUN_RAYS);
        }
    }
    None
}

// --- Moon ------------------------------------------------------------------------------------

const MOON_FILL: Color = [248, 234, 176];
const MOON_OUTLINE: Color = [118, 100, 48];
const MOON_BODY: (f32, f32, f32) = (15.4, 16.6, 11.2);
const MOON_BITE: (f32, f32, f32) = (21.0, 12.0, 9.4);

fn moon_inside(x: f32, y: f32) -> Option<Color> {
    let body = distance(x, y, MOON_BODY.0, MOON_BODY.1) - MOON_BODY.2;
    let bite = distance(x, y, MOON_BITE.0, MOON_BITE.1) - MOON_BITE.2;
    // Crescent = inside the body circle and outside the bite circle.
    let crescent = body.max(-bite);
    if crescent > 0.0 {
        return None;
    }
    Some(if crescent <= -OUTLINE {
        MOON_FILL
    } else {
        MOON_OUTLINE
    })
}

// --- Geometry --------------------------------------------------------------------------------

fn distance(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()
}

fn distance_to_segment(x: f32, y: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    let (vx, vy) = (to.0 - from.0, to.1 - from.1);
    let (wx, wy) = (x - from.0, y - from.1);
    let length_sq = vx * vx + vy * vy;
    let t = if length_sq == 0.0 {
        0.0
    } else {
        ((wx * vx + wy * vy) / length_sq).clamp(0.0, 1.0)
    };
    distance(x, y, from.0 + vx * t, from.1 + vy * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque_count(rgba: &[u8]) -> usize {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 200)
            .count()
    }

    fn transparent_edge(rgba: &[u8]) -> bool {
        let size = SIZE as usize;
        let alpha = |x: usize, y: usize| rgba[(y * size + x) * 4 + 3];
        (0..size).all(|i| {
            alpha(i, 0) == 0
                && alpha(i, size - 1) == 0
                && alpha(0, i) == 0
                && alpha(size - 1, i) == 0
        })
    }

    #[test]
    fn icons_are_32px_rgba_with_visible_content_and_clear_edges() {
        for theme in [Theme::Light, Theme::Dark] {
            let rgba = pixels(theme);
            assert_eq!(rgba.len(), (SIZE * SIZE * 4) as usize);
            let visible = opaque_count(&rgba);
            assert!(
                (150..700).contains(&visible),
                "{theme}: {visible} opaque pixels"
            );
            assert!(
                transparent_edge(&rgba),
                "{theme}: border pixels must stay transparent"
            );
        }
    }

    #[test]
    fn light_and_dark_icons_differ() {
        assert_ne!(pixels(Theme::Light), pixels(Theme::Dark));
    }

    #[test]
    fn sun_is_left_right_and_top_bottom_symmetric() {
        let rgba = pixels(Theme::Light);
        let size = SIZE as usize;
        let at = |x: usize, y: usize| rgba[(y * size + x) * 4 + 3];
        for y in 0..size {
            for x in 0..size {
                assert_eq!(at(x, y), at(size - 1 - x, y), "mirror x at ({x},{y})");
                assert_eq!(at(x, y), at(x, size - 1 - y), "mirror y at ({x},{y})");
            }
        }
    }
}
