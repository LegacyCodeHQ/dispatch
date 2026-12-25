//! The menu-bar icon: Lucide's `git-branch`, drawn as a macOS template image so the menu bar
//! tints it for light and dark, with a badge variant for when something needs you.
//!
//! A template image is one colour, so the badge is a solid dot cut out of the glyph's corner
//! rather than the design's red dot; the panel's header carries the red.

use rune::TrayIcon;

/// Pixels per side of the 18-point icon at 2×.
const SIZE: usize = 36;
/// Lucide's grid is 24 units; the glyph fills the icon.
const UNIT: f32 = SIZE as f32 / 24.0;

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

fn distance(p: (f32, f32), q: (f32, f32)) -> f32 {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

/// Distance in grid units from `p` to the centre line of `git-branch`: `M15 6a9 9 0 0 0-9 9V3`,
/// a circle of radius 3 at (18, 6) and one at (6, 18).
fn glyph_distance(p: (f32, f32)) -> f32 {
    let stem = segment_distance(p, (6.0, 3.0), (6.0, 15.0));
    // The quarter circle of radius 9 about (15, 15) from (15, 6) to (6, 15).
    let arc = if p.0 <= 15.0 && p.1 <= 15.0 {
        (distance(p, (15.0, 15.0)) - 9.0).abs()
    } else {
        distance(p, (15.0, 6.0)).min(distance(p, (6.0, 15.0)))
    };
    let top = (distance(p, (18.0, 6.0)) - 3.0).abs();
    let bottom = (distance(p, (6.0, 18.0)) - 3.0).abs();
    stem.min(arc).min(top).min(bottom)
}

/// The icon; with `badge`, a dot at the lower right with a clear ring around it.
pub fn icon(badge: bool) -> TrayIcon {
    render(&crate::identity::BUILD.menu_icon, badge)
}

fn render(mark: &dispatch::MenuIcon, badge: bool) -> TrayIcon {
    let width = match mark {
        dispatch::MenuIcon::BranchOnly => SIZE,
        dispatch::MenuIcon::BranchWithChevrons => 66,
    };
    let mut pixels = vec![0u8; width * SIZE * 4];
    let dot = (19.5, 19.5);
    for y in 0..SIZE {
        for x in 0..width {
            let p = ((x as f32 + 0.5) / UNIT, (y as f32 + 0.5) / UNIT);
            // Coverage of a 2-unit stroke, antialiased over one pixel.
            let d = if x < SIZE {
                glyph_distance(p)
            } else {
                // Mirror the two strokes of < about the horizontal and vertical axes.
                let q = (34.5 - (p.0 - 34.5).abs(), 12.0 - (p.1 - 12.0).abs());
                segment_distance(q, (27.0, 12.0), (32.0, 7.0))
            };
            let mut alpha = (1.0 + 0.5 / UNIT - d) * UNIT;
            if badge {
                let d = distance(p, dot);
                let cut = (d - 5.0) * UNIT; // the ring of clear space
                alpha = alpha.min(cut).max((4.0 - d) * UNIT + 0.5);
            }
            let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[(y * width + x) * 4..][..4].copy_from_slice(&[0, 0, 0, a]);
        }
    }
    TrayIcon::rgba(width as u32, SIZE as u32, pixels).point_size(width as f32 / 2.0, 18.0).template(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(badge: bool) -> Vec<u8> {
        let icon = render(&dispatch::MenuIcon::BranchOnly, badge);
        let bitmap = icon.bitmaps().next().expect("one bitmap");
        bitmap.rgba.chunks(4).map(|p| p[3]).collect()
    }

    #[test]
    fn development_extends_the_glyph_without_moving_the_badge() {
        for badge in [false, true] {
            let dev = render(&dispatch::MenuIcon::BranchWithChevrons, badge);
            let bitmap = dev.bitmaps().next().unwrap();
            let pixels: Vec<_> = bitmap.rgba.chunks_exact(4).map(|p| p[3]).collect();
            assert_eq!(pixels.len(), 66 * SIZE);
            let plain = alpha(badge);
            for (row, original) in pixels.chunks_exact(66).zip(plain.chunks_exact(SIZE)) {
                assert_eq!(&row[..SIZE], original);
            }
            assert!(pixels.chunks_exact(66).any(|row| row[SIZE..].iter().any(|&a| a == 255)));
        }
    }

    #[test]
    fn the_glyph_has_ink_and_the_badge_adds_a_dot() {
        let plain = alpha(false);
        let badged = alpha(true);
        let ink = |a: &[u8]| a.iter().filter(|&&v| v > 128).count();
        assert!(ink(&plain) > 150, "the branch glyph is drawn");
        // The dot's centre (19.5, 19.5 in grid units) is clear without the badge, solid with it.
        let centre = (19.5 * UNIT) as usize * SIZE + (19.5 * UNIT) as usize;
        assert_eq!(plain[centre], 0);
        assert_eq!(badged[centre], 255);
    }
}
