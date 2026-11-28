//! Fitting a site icon to its Essentials tile: decode, measure and, when it
//! would not read, redraw.

use std::hint::black_box;
use std::sync::Arc;

use tandem_favicons::fix::{Fix, fit};
use tandem_favicons::pixels::{Pixels, encode_png};
use tandem_ui_mac::model::icon_fit::{IconFits, backdrop};

use crate::{ms, within, within_each};

/// A `side` square icon: a disc drawn by `paint`, with a hole of `hole` times
/// its radius, on transparency.
fn disc(side: u32, hole: f64, paint: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let c = f64::from(side) / 2.0 - 0.5;
    let mut px = Pixels::filled(side, side, [0; 4]);
    for y in 0..side {
        for x in 0..side {
            let d = (f64::from(x) - c).hypot(f64::from(y) - c);
            if d <= c && d >= c * hole {
                let [r, g, b] = paint(x, y);
                let at = ((y * side + x) * 4) as usize;
                px.rgba[at..at + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
    encode_png(&px).unwrap()
}

/// Four bright quarters, like a mail or office suite icon. Reads as it is.
fn colored(side: u32) -> Vec<u8> {
    disc(side, 0.0, |x, y| match (x < side / 2, y < side / 2) {
        (true, true) => [0xEA, 0x43, 0x35],
        (false, true) => [0xFB, 0xBC, 0x04],
        (true, false) => [0x34, 0xA8, 0x53],
        (false, false) => [0x42, 0x85, 0xF4],
    })
}

/// A white ring, like a monochrome logo mark. Lost on the light tile, so it
/// is tinted to ink.
fn faint_glyph(side: u32) -> Vec<u8> {
    disc(side, 0.4, |_, _| [0xFF, 0xFF, 0xFF])
}

#[test]
fn fitting_a_typical_icon() {
    let icon = colored(32);
    let tile = backdrop(false);
    assert_eq!(fit(&[&icon], &tile).fix, Fix::AsIs);
    within("favicon fit, 32 px icon", ms(10), || {
        black_box(fit(&[&icon], &tile));
    });
}

#[test]
fn fitting_an_icon_that_needs_a_tint() {
    let icon = faint_glyph(64);
    let tile = backdrop(false);
    assert_eq!(fit(&[&icon], &tile).fix, Fix::Tint);
    within("favicon fit, 64 px glyph tinted", ms(40), || {
        black_box(fit(&[&icon], &tile));
    });
}

#[test]
fn fitting_a_tile_with_three_candidates() {
    // A page icon, then the site's icons for both appearances, as a tile has.
    let candidates: Vec<Arc<[u8]>> = [faint_glyph(32), faint_glyph(64), colored(64)]
        .into_iter()
        .map(Arc::from)
        .collect();
    within_each(
        "favicon fit, tile with 3 candidates",
        ms(50),
        IconFits::default,
        |mut fits| {
            black_box(fits.fit(&candidates, false));
        },
    );
}
