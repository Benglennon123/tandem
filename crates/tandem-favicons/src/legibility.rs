//! How well an icon reads on the tile it sits on.
//!
//! Contrast is measured the way WCAG does, from relative luminance. Each pixel
//! is laid over the tile at its own alpha, and the share of the icon's ink that
//! stands clear of the tile decides whether the icon reads. An icon that brings
//! its own opaque background reads on anything, as long as it shows something.

use crate::pixels::{Pixels, Rgb};

/// Least contrast, against the tile, for a pixel to count as legible. Lower than
/// the 3:1 WCAG asks of controls: a favicon is a picture, not a label, and its
/// shape carries it once most of it stands clear of the tile.
pub const MIN_CONTRAST: f64 = 2.0;
/// Share of an icon's ink that must reach [`MIN_CONTRAST`] for it to read.
pub const MIN_LEGIBLE_SHARE: f64 = 0.4;
/// Share of nearly opaque pixels from which an icon brings its own background.
/// A filled circle covers 79 percent of its square.
const SELF_PLATED: f64 = 0.75;
/// Below this coverage an icon shows nothing worth a tile.
const BLANK_COVERAGE: f64 = 0.02;
/// Mean chroma below which an icon is one color: a glyph that can take a tint.
const MONO_CHROMA: f64 = 0.12;
/// A solid pixel this far from the icon's mean color, on any channel, is detail.
const DETAIL_STEP: f64 = 0.1;
/// Share of solid pixels that must be detail for an opaque icon to show a shape.
const MIN_DETAIL: f64 = 0.02;

/// Where an icon is drawn: the tile under it, and the ink that reads on that tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backdrop {
    /// The tile color the icon sits on.
    pub tile: Rgb,
    /// The ink of the same appearance, for tints and plates.
    pub ink: Rgb,
}

/// Relative luminance of an sRGB color, from 0 (black) to 1 (white).
#[must_use]
pub fn luminance(rgb: Rgb) -> f64 {
    lum(unit(rgb))
}

fn lum([r, g, b]: [f64; 3]) -> f64 {
    let lin = |c: f64| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

fn unit(rgb: Rgb) -> [f64; 3] {
    rgb.map(|c| f64::from(c) / 255.0)
}

/// WCAG contrast ratio of two luminances, from 1 to 21.
#[must_use]
pub fn contrast(a: f64, b: f64) -> f64 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What an icon is made of, independent of where it sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Mean alpha over the whole square.
    pub coverage: f64,
    /// Share of pixels that are nearly opaque.
    pub opaque: f64,
    /// Alpha-weighted mean luminance of the icon's ink.
    pub luminance: f64,
    /// Alpha-weighted mean chroma, from 0 (grey) to 1.
    pub chroma: f64,
    /// Share of solid pixels that differ from the icon's mean color.
    pub detail: f64,
}

impl Look {
    /// Measures `px`.
    #[must_use]
    pub fn of(px: &Pixels) -> Self {
        let n = px.len().max(1) as f64;
        let (mut weight, mut opaque, mut lum_sum, mut chroma_sum) = (0.0_f64, 0.0_f64, 0.0, 0.0);
        let (mut solid, mut mean) = (0.0_f64, [0.0_f64; 3]);
        for p in px.iter() {
            let a = f64::from(p[3]) / 255.0;
            let c = unit([p[0], p[1], p[2]]);
            weight += a;
            lum_sum += a * lum(c);
            chroma_sum +=
                a * (c.iter().copied().fold(0.0, f64::max) - c.iter().copied().fold(1.0, f64::min));
            if a >= 0.9 {
                opaque += 1.0;
            }
            if a >= 0.5 {
                solid += 1.0;
                (0..3).for_each(|i| mean[i] += c[i]);
            }
        }
        let mean = mean.map(|m| m / solid.max(1.0));
        let detailed = px
            .iter()
            .filter(|p| p[3] >= 128)
            .filter(|p| {
                let c = unit([p[0], p[1], p[2]]);
                (0..3).any(|i| (c[i] - mean[i]).abs() > DETAIL_STEP)
            })
            .count() as f64;
        let w = weight.max(f64::EPSILON);
        Self {
            coverage: weight / n,
            opaque: opaque / n,
            luminance: lum_sum / w,
            chroma: chroma_sum / w,
            detail: detailed / solid.max(1.0),
        }
    }

    /// True when the icon shows nothing: all but empty, or one flat opaque color.
    #[must_use]
    pub fn blank(&self) -> bool {
        self.coverage < BLANK_COVERAGE || (self.self_plated() && self.detail < MIN_DETAIL)
    }

    /// True when the icon is one color, so a tint keeps its whole shape.
    #[must_use]
    pub fn monochrome(&self) -> bool {
        self.chroma < MONO_CHROMA
    }

    /// True when the icon fills its square, bringing its own background.
    #[must_use]
    pub fn self_plated(&self) -> bool {
        self.opaque >= SELF_PLATED
    }
}

/// Alpha-weighted share of `px`'s ink that reaches [`MIN_CONTRAST`] against
/// `tile` once laid over it. 0 for an empty icon.
#[must_use]
pub fn legible_share(px: &Pixels, tile: Rgb) -> f64 {
    let bg = unit(tile);
    let bg_lum = lum(bg);
    let (mut total, mut clear) = (0.0, 0.0);
    for p in px.iter() {
        let a = f64::from(p[3]) / 255.0;
        if a == 0.0 {
            continue;
        }
        let c = unit([p[0], p[1], p[2]]);
        let over = [0, 1, 2].map(|i| a * c[i] + (1.0 - a) * bg[i]);
        total += a;
        if contrast(lum(over), bg_lum) >= MIN_CONTRAST {
            clear += a;
        }
    }
    if total == 0.0 { 0.0 } else { clear / total }
}

/// True when `px` reads on `tile`: it shows something, and either brings its own
/// background or enough of it stands clear of the tile.
#[must_use]
pub fn reads_on(px: &Pixels, tile: Rgb) -> bool {
    let look = Look::of(px);
    !look.blank() && (look.self_plated() || legible_share(px, tile) >= MIN_LEGIBLE_SHARE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(luminance([0, 0, 0]), luminance([255, 255, 255])) - 21.0).abs() < 1e-9);
        assert!((contrast(0.3, 0.3) - 1.0).abs() < 1e-9);
        assert!((luminance([0x80, 0x80, 0x80]) - 0.2158).abs() < 1e-3);
    }

    #[test]
    fn a_black_glyph_vanishes_on_ink_and_reads_on_paper() {
        let glyph = black_glyph();
        assert!(legible_share(&glyph, DARK.tile) < 0.05);
        assert!(!reads_on(&glyph, DARK.tile));
        assert!(legible_share(&glyph, LIGHT.tile) > 0.95);
        assert!(reads_on(&glyph, LIGHT.tile));
        let look = Look::of(&glyph);
        assert!(look.monochrome() && !look.self_plated() && !look.blank());
    }

    #[test]
    fn a_white_glyph_is_the_mirror_case() {
        let glyph = white_glyph();
        assert!(reads_on(&glyph, DARK.tile));
        assert!(!reads_on(&glyph, LIGHT.tile));
        assert!(Look::of(&glyph).monochrome());
    }

    #[test]
    fn a_colored_icon_reads_in_both() {
        let icon = colored_icon();
        assert!(reads_on(&icon, DARK.tile));
        assert!(reads_on(&icon, LIGHT.tile));
        assert!(!Look::of(&icon).monochrome());
    }

    #[test]
    fn an_opaque_icon_brings_its_own_background() {
        let icon = plated_icon();
        assert!(Look::of(&icon).self_plated());
        assert!(reads_on(&icon, DARK.tile));
        assert!(reads_on(&icon, LIGHT.tile));
    }

    #[test]
    fn transparent_and_flat_icons_are_blank() {
        let clear = transparent_icon();
        assert!(Look::of(&clear).blank());
        assert!(!reads_on(&clear, LIGHT.tile));
        assert_eq!(legible_share(&clear, LIGHT.tile), 0.0);
        let flat = Pixels::filled(32, 32, [200, 40, 40, 255]);
        assert!(Look::of(&flat).blank());
    }

    #[test]
    fn a_dark_colored_icon_is_lost_on_ink_but_is_not_a_glyph() {
        let icon = navy_icon();
        assert!(!reads_on(&icon, DARK.tile));
        assert!(reads_on(&icon, LIGHT.tile));
        assert!(!Look::of(&icon).monochrome());
    }
}
