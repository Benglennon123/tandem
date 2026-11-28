//! Test icons drawn in code, so no test needs the network or a file.
//!
//! The backdrops are the `tile-rest` colors from `docs/brand.md`: `wash` at 50
//! percent over `paper`, with that appearance's `ink`.

use crate::legibility::Backdrop;
use crate::pixels::{Pixels, Rgb, encode_png};

/// Paper: the light tile and its ink.
pub(crate) const LIGHT: Backdrop = Backdrop {
    tile: [0xF0, 0xED, 0xE5],
    ink: [0x22, 0x20, 0x1C],
};
/// Ink: the dark tile and its ink.
pub(crate) const DARK: Backdrop = Backdrop {
    tile: [0x20, 0x1F, 0x1C],
    ink: [0xF2, 0xEE, 0xE6],
};

const SIDE: u32 = 32;

/// A disc with a hole, like a monochrome logo mark, in `rgb` on transparency.
pub(crate) fn glyph(rgb: Rgb) -> Pixels {
    draw(|x, y| {
        let d = dist(x, y);
        (6.0..=15.0)
            .contains(&d)
            .then_some([rgb[0], rgb[1], rgb[2], 255])
    })
}

/// GitHub's mark is `#24292E` on transparency.
pub(crate) fn black_glyph() -> Pixels {
    glyph([0x24, 0x29, 0x2E])
}

/// A white mark on transparency.
pub(crate) fn white_glyph() -> Pixels {
    glyph([0xFF, 0xFF, 0xFF])
}

/// Four bright colors in a disc, like a mail or office suite icon.
pub(crate) fn colored_icon() -> Pixels {
    draw(|x, y| {
        let rgb = match (x < SIDE / 2, y < SIDE / 2) {
            (true, true) => [0xEA, 0x43, 0x35],
            (false, true) => [0xFB, 0xBC, 0x04],
            (true, false) => [0x34, 0xA8, 0x53],
            (false, false) => [0x42, 0x85, 0xF4],
        };
        (dist(x, y) <= 15.0).then_some([rgb[0], rgb[1], rgb[2], 255])
    })
}

/// A dark navy mark that is colored, so it is no glyph to tint.
pub(crate) fn navy_icon() -> Pixels {
    draw(|x, y| {
        let rgb = if x < SIDE / 2 {
            [0x1B, 0x2A, 0x6B]
        } else {
            [0x5A, 0x12, 0x30]
        };
        (dist(x, y) <= 15.0).then_some([rgb[0], rgb[1], rgb[2], 255])
    })
}

/// An opaque blue square with a white block, like a calendar icon.
pub(crate) fn plated_icon() -> Pixels {
    draw(|x, y| {
        let inner = (8..24).contains(&x) && (10..22).contains(&y);
        Some(if inner {
            [255, 255, 255, 255]
        } else {
            [0x1A, 0x73, 0xE8, 255]
        })
    })
}

/// Nothing at all.
pub(crate) fn transparent_icon() -> Pixels {
    Pixels::filled(SIDE, SIDE, [0; 4])
}

/// `px` as PNG bytes.
pub(crate) fn png(px: &Pixels) -> Vec<u8> {
    encode_png(px).expect("fixture encodes")
}

fn dist(x: u32, y: u32) -> f64 {
    let c = f64::from(SIDE) / 2.0 - 0.5;
    (f64::from(x) - c).hypot(f64::from(y) - c)
}

fn draw(f: impl Fn(u32, u32) -> Option<[u8; 4]>) -> Pixels {
    let mut px = Pixels::filled(SIDE, SIDE, [0; 4]);
    for y in 0..SIDE {
        for x in 0..SIDE {
            if let Some(c) = f(x, y) {
                let i = ((y * SIDE + x) * 4) as usize;
                px.rgba[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    px
}
