//! Making an icon read on its tile, and telling icons apart.
//!
//! [`fit`] takes an icon's candidates best first, such as the page's own
//! favicon and the site's icon for this appearance, and picks what the tile
//! shows. In order of preference:
//!
//! 1. The first candidate that reads as it is.
//! 2. A one-color glyph, tinted to the appearance's ink, like a template image.
//! 3. Any other icon, on a small ink plate inside the tile.
//! 4. Nothing: the tile shows its letter.
//!
//! The sizes mirror the `essential-plate` token in `docs/brand.md`.

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::legibility::{Backdrop, Look, MIN_LEGIBLE_SHARE, legible_share, luminance};
use crate::pixels::{Pixels, WORK_PX, decode, encode_png};

/// Plate corner radius as a share of its side: 5 pt on the 20 pt icon.
const PLATE_RADIUS: f64 = 0.25;
/// Side of the icon on a plate, as a share of the plate.
const PLATE_ICON: f64 = 0.7;
/// Luminance range within a glyph below which it is one tone throughout.
const ONE_TONE: f64 = 0.2;
/// Side of the grid an icon is reduced to for its fingerprint.
const PRINT_GRID: u32 = 8;

/// How an icon is made to read on its backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// It reads as it is.
    AsIs,
    /// A one-color glyph, drawn in the appearance's ink.
    Tint,
    /// Drawn on an ink plate.
    Plate,
    /// It shows nothing. The tile shows its letter.
    Letter,
}

/// What a tile shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// Candidate `n`'s own bytes.
    Original(usize),
    /// A redrawn icon, as PNG.
    Redrawn(Vec<u8>),
    /// No icon: the letter.
    Letter,
}

/// The outcome of [`fit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    /// What to show.
    pub shown: Shown,
    /// How it was made to read.
    pub fix: Fix,
    /// Equal for icons that look the same once shown. 0 for the letter.
    pub print: u64,
}

/// The fix `px` needs to read on `backdrop`.
#[must_use]
pub fn fix_for(px: &Pixels, backdrop: &Backdrop) -> Fix {
    let look = Look::of(px);
    if look.blank() {
        Fix::Letter
    } else if look.self_plated() || legible_share(px, backdrop.tile) >= MIN_LEGIBLE_SHARE {
        Fix::AsIs
    } else if look.monochrome() {
        Fix::Tint
    } else {
        Fix::Plate
    }
}

/// Picks what a tile shows from `candidates`, best first, on `backdrop`.
/// Bytes that are not a known image format are shown as they are when nothing
/// better exists, since the chrome may still draw them.
#[must_use]
pub fn fit(candidates: &[&[u8]], backdrop: &Backdrop) -> Fitted {
    let decoded: Vec<Option<Pixels>> = candidates.iter().map(|b| decode(b)).collect();
    let fixes: Vec<Option<Fix>> = decoded
        .iter()
        .map(|px| px.as_ref().map(|px| fix_for(px, backdrop)))
        .collect();
    let first = |want: Fix| fixes.iter().position(|f| *f == Some(want));
    if let Some(n) = first(Fix::AsIs) {
        let print = decoded[n].as_ref().map_or(0, fingerprint);
        return fitted(Shown::Original(n), Fix::AsIs, print);
    }
    for (fix, redraw) in [
        (Fix::Tint, tint as fn(&Pixels, &Backdrop) -> Pixels),
        (Fix::Plate, plate),
    ] {
        let Some(px) = first(fix).and_then(|n| decoded[n].as_ref()) else {
            continue;
        };
        let out = redraw(px, backdrop);
        if let Some(png) = encode_png(&out) {
            return fitted(Shown::Redrawn(png), fix, fingerprint(&out));
        }
    }
    if let Some(n) = decoded.iter().position(Option::is_none) {
        let mut h = DefaultHasher::new();
        candidates[n].hash(&mut h);
        return fitted(Shown::Original(n), Fix::AsIs, h.finish());
    }
    fitted(Shown::Letter, Fix::Letter, 0)
}

fn fitted(shown: Shown, fix: Fix, print: u64) -> Fitted {
    Fitted { shown, fix, print }
}

/// `px` drawn in `backdrop`'s ink, keeping its shape. A glyph of one tone keeps
/// its alpha. A glyph with light and dark parts keeps the parts in its main
/// tone, the one that was lost on the tile, so holes stay holes.
#[must_use]
pub fn tint(px: &Pixels, backdrop: &Backdrop) -> Pixels {
    let dark_tile = luminance(backdrop.tile) < 0.5;
    let lums: Vec<f64> = px.iter().map(|p| luminance([p[0], p[1], p[2]])).collect();
    let solid = || {
        px.iter()
            .zip(&lums)
            .filter(|(p, _)| p[3] >= 128)
            .map(|(_, l)| *l)
    };
    let (lo, hi) = (solid().fold(1.0, f64::min), solid().fold(0.0, f64::max));
    let range = hi - lo;
    let mut out = px.clone();
    for (p, l) in out.rgba.as_chunks_mut::<4>().0.iter_mut().zip(lums) {
        let weight = if range < ONE_TONE {
            1.0
        } else if dark_tile {
            (hi - l) / range
        } else {
            (l - lo) / range
        };
        p[..3].copy_from_slice(&backdrop.ink);
        p[3] = channel(f64::from(p[3]) * weight.clamp(0.0, 1.0));
    }
    out
}

/// `px` centered on a rounded plate of `backdrop`'s ink, [`WORK_PX`] square.
#[must_use]
pub fn plate(px: &Pixels, backdrop: &Backdrop) -> Pixels {
    let side = WORK_PX;
    let mut out = Pixels::filled(side, side, [0; 4]);
    let s = f64::from(side);
    let r = s * PLATE_RADIUS;
    for y in 0..side {
        for x in 0..side {
            let cover = rounded_cover(f64::from(x) + 0.5, f64::from(y) + 0.5, s, r);
            let ink = backdrop.ink;
            set(
                &mut out,
                x,
                y,
                [ink[0], ink[1], ink[2], channel(255.0 * cover)],
            );
        }
    }
    let inner = (s * PLATE_ICON).round();
    let scale = inner / f64::from(px.width.max(px.height));
    let (w, h) = (
        size(f64::from(px.width) * scale),
        size(f64::from(px.height) * scale),
    );
    let icon = px.clone().resized(w, h);
    let (ox, oy) = ((side - w) / 2, (side - h) / 2);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let src: [u8; 4] = [
                icon.rgba[i],
                icon.rgba[i + 1],
                icon.rgba[i + 2],
                icon.rgba[i + 3],
            ];
            let dst = get(&out, ox + x, oy + y);
            set(&mut out, ox + x, oy + y, over(src, dst));
        }
    }
    out
}

/// Coverage of a pixel centered at `x`, `y` by a rounded square of side `s`.
fn rounded_cover(x: f64, y: f64, s: f64, r: f64) -> f64 {
    let cx = x.clamp(r, s - r);
    let cy = y.clamp(r, s - r);
    let d = (x - cx).hypot(y - cy);
    (r - d + 0.5).clamp(0.0, 1.0)
}

/// `src` over `dst`, both straight alpha.
fn over(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = f64::from(src[3]) / 255.0;
    let da = f64::from(dst[3]) / 255.0;
    let a = sa + da * (1.0 - sa);
    if a <= 0.0 {
        return [0; 4];
    }
    let mix = |i: usize| (f64::from(src[i]) * sa + f64::from(dst[i]) * da * (1.0 - sa)) / a;
    [
        channel(mix(0)),
        channel(mix(1)),
        channel(mix(2)),
        channel(a * 255.0),
    ]
}

/// A fingerprint of how `px` looks: equal for the same picture, whatever its
/// size or encoding. Alpha-weighted color on a coarse grid, a few levels each.
#[must_use]
pub fn fingerprint(px: &Pixels) -> u64 {
    let small = px.clone().resized(PRINT_GRID, PRINT_GRID);
    let mut h = DefaultHasher::new();
    for p in small.iter() {
        let a = u16::from(p[3]);
        // Premultiply, then keep three bits a channel.
        let q = |c: u8| ((u16::from(c) * a / 255) >> 5) as u8;
        [q(p[0]), q(p[1]), q(p[2]), p[3] >> 5].hash(&mut h);
    }
    h.finish()
}

fn get(px: &Pixels, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * px.width + x) * 4) as usize;
    [px.rgba[i], px.rgba[i + 1], px.rgba[i + 2], px.rgba[i + 3]]
}

fn set(px: &mut Pixels, x: u32, y: u32, c: [u8; 4]) {
    let i = ((y * px.width + x) * 4) as usize;
    px.rgba[i..i + 4].copy_from_slice(&c);
}

fn channel(v: f64) -> u8 {
    // Clamped to the byte range first, so the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let c = v.round().clamp(0.0, 255.0) as u8;
    c
}

fn size(v: f64) -> u32 {
    // At most WORK_PX, so the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = v.round().max(1.0) as u32;
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    fn fit_one(px: &Pixels, b: &Backdrop) -> Fitted {
        let bytes = png(px);
        fit(&[&bytes], b)
    }

    fn redrawn(f: &Fitted) -> Pixels {
        match &f.shown {
            Shown::Redrawn(png) => decode(png).unwrap(),
            other => panic!("not redrawn: {other:?}"),
        }
    }

    #[test]
    fn each_fixture_gets_the_fix_it_needs() {
        assert_eq!(fix_for(&black_glyph(), &LIGHT), Fix::AsIs);
        assert_eq!(fix_for(&black_glyph(), &DARK), Fix::Tint);
        assert_eq!(fix_for(&white_glyph(), &DARK), Fix::AsIs);
        assert_eq!(fix_for(&white_glyph(), &LIGHT), Fix::Tint);
        assert_eq!(fix_for(&colored_icon(), &DARK), Fix::AsIs);
        assert_eq!(fix_for(&colored_icon(), &LIGHT), Fix::AsIs);
        assert_eq!(fix_for(&plated_icon(), &DARK), Fix::AsIs);
        assert_eq!(fix_for(&navy_icon(), &DARK), Fix::Plate);
        assert_eq!(fix_for(&navy_icon(), &LIGHT), Fix::AsIs);
        assert_eq!(fix_for(&transparent_icon(), &DARK), Fix::Letter);
    }

    #[test]
    fn a_black_glyph_on_ink_is_tinted_to_ink_and_then_reads() {
        let got = fit_one(&black_glyph(), &DARK);
        assert_eq!(got.fix, Fix::Tint);
        let px = redrawn(&got);
        assert!(crate::legibility::reads_on(&px, DARK.tile));
        // Every visible pixel is the ink, and the shape is kept.
        assert!(px.iter().filter(|p| p[3] > 0).all(|p| p[..3] == DARK.ink));
        let alphas = |p: &Pixels| p.iter().map(|c| c[3]).collect::<Vec<_>>();
        assert_eq!(alphas(&px), alphas(&black_glyph()));
    }

    #[test]
    fn a_white_glyph_on_paper_is_tinted_to_paper_ink() {
        let got = fit_one(&white_glyph(), &LIGHT);
        assert_eq!(got.fix, Fix::Tint);
        let px = redrawn(&got);
        assert!(crate::legibility::reads_on(&px, LIGHT.tile));
        assert!(px.iter().filter(|p| p[3] > 0).all(|p| p[..3] == LIGHT.ink));
    }

    #[test]
    fn a_two_tone_glyph_keeps_its_holes() {
        // A dark disc with a light, opaque center: on ink, the dark part is the
        // shape and the light center must stay empty.
        let mut px = black_glyph();
        for y in 12..20 {
            for x in 12..20 {
                set(&mut px, x, y, [250, 250, 250, 255]);
            }
        }
        let out = tint(&px, &DARK);
        assert_eq!(get(&out, 16, 16)[3], 0);
        assert_eq!(get(&out, 16, 2)[3], 255);
    }

    #[test]
    fn a_dark_colored_icon_goes_on_an_ink_plate() {
        let got = fit_one(&navy_icon(), &DARK);
        assert_eq!(got.fix, Fix::Plate);
        let px = redrawn(&got);
        assert_eq!((px.width, px.height), (WORK_PX, WORK_PX));
        // The plate is ink, rounded at the corners, with the icon in the middle.
        assert_eq!(
            get(&px, 32, 2),
            [DARK.ink[0], DARK.ink[1], DARK.ink[2], 255]
        );
        assert_eq!(get(&px, 0, 0)[3], 0);
        assert_ne!(&get(&px, 32, 32)[..3], &DARK.ink[..]);
        assert!(crate::legibility::reads_on(&px, DARK.tile));
    }

    #[test]
    fn readable_icons_are_shown_untouched() {
        let got = fit_one(&colored_icon(), &DARK);
        assert_eq!((got.shown, got.fix), (Shown::Original(0), Fix::AsIs));
        let got = fit_one(&black_glyph(), &LIGHT);
        assert_eq!(got.shown, Shown::Original(0));
    }

    #[test]
    fn a_better_candidate_wins_over_a_fix() {
        // The page reported its light icon, the site has a dark one.
        let (page, site) = (png(&black_glyph()), png(&white_glyph()));
        let got = fit(&[&page, &site], &DARK);
        assert_eq!(got.shown, Shown::Original(1));
        // A tint still beats a plate, whatever the order.
        let navy = png(&navy_icon());
        assert_eq!(fit(&[&navy, &page], &DARK).fix, Fix::Tint);
    }

    #[test]
    fn blank_icons_leave_the_letter() {
        let got = fit_one(&transparent_icon(), &LIGHT);
        assert_eq!(
            (got.shown, got.fix, got.print),
            (Shown::Letter, Fix::Letter, 0)
        );
        assert_eq!(fit(&[], &LIGHT).shown, Shown::Letter);
    }

    #[test]
    fn unknown_bytes_are_shown_as_they_are_when_nothing_else_reads() {
        let svg = b"<svg/>".to_vec();
        let clear = png(&transparent_icon());
        assert_eq!(fit(&[&clear, &svg], &LIGHT).shown, Shown::Original(1));
        let colored = png(&colored_icon());
        assert_eq!(fit(&[&svg, &colored], &LIGHT).shown, Shown::Original(1));
    }

    #[test]
    fn fingerprints_match_the_same_picture_only() {
        let a = black_glyph();
        let big = a.clone().resized(64, 64);
        assert_eq!(fingerprint(&a), fingerprint(&big));
        assert_ne!(fingerprint(&a), fingerprint(&white_glyph()));
        assert_ne!(fingerprint(&a), fingerprint(&colored_icon()));
    }
}
