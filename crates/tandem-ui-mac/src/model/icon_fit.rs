//! Making every Essentials tile's icon read, and keeping tiles apart.
//!
//! The pixel work is `tandem_favicons::fix`. This feeds it the brand's tile and
//! ink colors for the appearance, remembers each answer so an icon is measured
//! once, and finds tiles that would look the same.
//!
//! For each tile the candidates are, best first: the page's own favicon, the
//! site's icon for this appearance, then the site's other icon. The first that
//! reads as it is wins. Otherwise a one-color glyph is tinted to ink, and any
//! other icon goes on an ink plate. A blank icon leaves the letter.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use tandem_core::TabId;
use tandem_favicons::fix::{Shown, fit};
use tandem_favicons::{Backdrop, SiteIcon, Tiles};

use crate::tokens::{Color, Rgb, TILE_REST};

/// Most answers remembered before the memo starts over.
const MEMO_MAX: usize = 512;

/// The `tile-rest` color an icon sits on: `wash` at [`TILE_REST`] over `paper`.
#[must_use]
pub fn tile_color(dark: bool) -> [u8; 3] {
    let (wash, paper) = (
        Color::Wash.pair().pick(dark),
        Color::Paper.pair().pick(dark),
    );
    let mix = |w: u8, p: u8| {
        let v = f64::from(w) * TILE_REST + f64::from(p) * (1.0 - TILE_REST);
        // Between two bytes, so the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let b = v.round() as u8;
        b
    };
    [
        mix(wash.r, paper.r),
        mix(wash.g, paper.g),
        mix(wash.b, paper.b),
    ]
}

/// Where an icon is drawn in an appearance: the tile, and the ink for tints and
/// plates. Never the accent: tiles are yours.
#[must_use]
pub fn backdrop(dark: bool) -> Backdrop {
    let Rgb { r, g, b } = Color::Ink.pair().pick(dark);
    Backdrop {
        tile: tile_color(dark),
        ink: [r, g, b],
    }
}

/// The tile colors of both appearances, for the icon fetcher.
#[must_use]
pub fn tiles() -> Tiles {
    Tiles {
        light: tile_color(false),
        dark: tile_color(true),
    }
}

/// An icon's candidates for one appearance, best first.
#[must_use]
pub fn candidates(page: Option<&Arc<[u8]>>, site: Option<&SiteIcon>, dark: bool) -> Vec<Arc<[u8]>> {
    let mut out: Vec<Arc<[u8]>> = page.cloned().into_iter().collect();
    if let Some(site) = site {
        out.push(Arc::clone(site.for_dark(dark)));
        out.push(Arc::clone(site.for_dark(!dark)));
    }
    out.dedup_by(|a, b| a == b);
    out
}

/// What a tile or row shows for one appearance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    /// PNG bytes to draw, or `None` for the letter.
    pub image: Option<Arc<[u8]>>,
    /// Equal for icons that look the same. 0 for the letter.
    pub print: u64,
}

impl Fitted {
    /// The letter, no icon.
    #[must_use]
    pub const fn letter() -> Self {
        Self {
            image: None,
            print: 0,
        }
    }
}

/// Fits icons to their tiles, remembering each answer.
#[derive(Debug, Default)]
pub struct IconFits {
    memo: HashMap<(u64, bool), Fitted>,
}

impl IconFits {
    /// What to show for `candidates`, best first, in the dark or light appearance.
    pub fn fit(&mut self, candidates: &[Arc<[u8]>], dark: bool) -> Fitted {
        if candidates.is_empty() {
            return Fitted::letter();
        }
        let mut h = DefaultHasher::new();
        candidates.hash(&mut h);
        let key = (h.finish(), dark);
        if let Some(found) = self.memo.get(&key) {
            return found.clone();
        }
        let bytes: Vec<&[u8]> = candidates.iter().map(|c| &**c).collect();
        let got = fit(&bytes, &backdrop(dark));
        let fitted = Fitted {
            image: match got.shown {
                Shown::Original(n) => candidates.get(n).cloned(),
                Shown::Redrawn(png) => Some(Arc::from(png)),
                Shown::Letter => None,
            },
            print: got.print,
        };
        if self.memo.len() >= MEMO_MAX {
            self.memo.clear();
        }
        self.memo.insert(key, fitted.clone());
        fitted
    }
}

/// Tiles that must show their letter so every tile reads apart: each tile whose
/// icon looks the same as another tile's. Tiles already on their letter are
/// left alone.
#[must_use]
pub fn look_alikes(tiles: &[(TabId, &Fitted)]) -> HashSet<TabId> {
    let mut seen: HashMap<u64, usize> = HashMap::new();
    for (_, f) in tiles.iter().filter(|(_, f)| f.image.is_some()) {
        *seen.entry(f.print).or_default() += 1;
    }
    tiles
        .iter()
        .filter(|(_, f)| f.image.is_some() && seen.get(&f.print).is_some_and(|n| *n > 1))
        .map(|(id, _)| *id)
        .collect()
}

#[cfg(test)]
mod tests {
    use tandem_favicons::pixels::{Pixels, decode, encode_png};

    use super::*;

    /// A ring in `rgb` on transparency, like a monochrome logo.
    fn ring(rgb: [u8; 3]) -> Arc<[u8]> {
        let mut px = Pixels::filled(32, 32, [0; 4]);
        for (i, p) in px.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((i % 32) as f64 - 15.5, (i / 32) as f64 - 15.5);
            let d = x.hypot(y);
            if (6.0..=15.0).contains(&d) {
                p.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
        Arc::from(encode_png(&px).unwrap())
    }

    fn colored() -> Arc<[u8]> {
        let mut px = Pixels::filled(32, 32, [0; 4]);
        for (i, p) in px.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let rgb = if i % 32 < 16 {
                [0xEA, 0x43, 0x35]
            } else {
                [0x42, 0x85, 0xF4]
            };
            p.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        Arc::from(encode_png(&px).unwrap())
    }

    const GITHUB_MARK: [u8; 3] = [0x24, 0x29, 0x2E];

    #[test]
    fn tiles_follow_the_brand_tokens() {
        assert_eq!(tile_color(false), [0xF0, 0xED, 0xE5]);
        assert_eq!(tile_color(true), [0x20, 0x1F, 0x1C]);
        assert_eq!(backdrop(true).ink, [0xF2, 0xEE, 0xE6]);
        assert_eq!(backdrop(false).ink, [0x22, 0x20, 0x1C]);
        assert_eq!(tiles().dark, tile_color(true));
    }

    #[test]
    fn a_black_mark_shows_as_is_in_light_and_in_ink_when_dark() {
        let mut fits = IconFits::default();
        let mark = ring(GITHUB_MARK);
        let light = fits.fit(&[Arc::clone(&mark)], false);
        assert!(Arc::ptr_eq(light.image.as_ref().unwrap(), &mark));
        let dark = fits.fit(&[Arc::clone(&mark)], true);
        let px = decode(dark.image.as_deref().unwrap()).unwrap();
        assert!(
            px.iter()
                .filter(|p| p[3] > 0)
                .all(|p| p[..3] == backdrop(true).ink)
        );
        assert_ne!(light.print, dark.print);
    }

    #[test]
    fn the_site_dark_icon_beats_a_page_favicon_lost_on_ink() {
        let page = ring(GITHUB_MARK);
        let site = SiteIcon {
            icon: ring(GITHUB_MARK),
            dark: Some(ring([0xF0, 0xF6, 0xFC])),
        };
        let mut fits = IconFits::default();
        let dark = candidates(Some(&page), Some(&site), true);
        let got = fits.fit(&dark, true);
        assert_eq!(got.image.as_ref(), site.dark.as_ref());
        // Back in light, the page's own favicon reads again.
        let light = candidates(Some(&page), Some(&site), false);
        assert_eq!(fits.fit(&light, false).image.as_ref(), Some(&page));
    }

    #[test]
    fn candidates_are_page_then_this_appearance_then_the_other() {
        let (page, light, dark) = (colored(), ring([0; 3]), ring([255; 3]));
        let site = SiteIcon {
            icon: Arc::clone(&light),
            dark: Some(Arc::clone(&dark)),
        };
        assert_eq!(
            candidates(Some(&page), Some(&site), true),
            [Arc::clone(&page), Arc::clone(&dark), Arc::clone(&light)]
        );
        assert_eq!(
            candidates(None, Some(&SiteIcon::single(Arc::clone(&light))), false),
            [light]
        );
        assert!(candidates(None, None, true).is_empty());
    }

    #[test]
    fn answers_are_remembered_per_appearance() {
        let mut fits = IconFits::default();
        let icon = [ring(GITHUB_MARK)];
        let a = fits.fit(&icon, true);
        let b = fits.fit(&icon, true);
        // The same redrawn bytes, so the view does not decode them again.
        assert!(Arc::ptr_eq(
            a.image.as_ref().unwrap(),
            b.image.as_ref().unwrap()
        ));
        assert_eq!(fits.memo.len(), 1);
        fits.fit(&icon, false);
        assert_eq!(fits.memo.len(), 2);
    }

    #[test]
    fn blank_icons_leave_the_letter() {
        let clear = Arc::from(encode_png(&Pixels::filled(16, 16, [0; 4])).unwrap());
        let mut fits = IconFits::default();
        assert_eq!(fits.fit(&[clear], true), Fitted::letter());
        assert_eq!(fits.fit(&[], true), Fitted::letter());
    }

    #[test]
    fn look_alike_tiles_fall_back_to_letters() {
        let mut fits = IconFits::default();
        let (a, b, c, d) = (TabId::new(), TabId::new(), TabId::new(), TabId::new());
        // Two pages of one site, the same icon encoded twice, and one other.
        let same_1 = fits.fit(&[ring(GITHUB_MARK)], false);
        let mut bigger = Pixels::filled(64, 64, [0; 4]);
        let small = decode(&ring(GITHUB_MARK)).unwrap();
        for y in 0..64 {
            for x in 0..64 {
                let s = ((y / 2) * 32 + x / 2) * 4;
                let o = (y * 64 + x) * 4;
                bigger.rgba[o..o + 4].copy_from_slice(&small.rgba[s..s + 4]);
            }
        }
        let same_2 = fits.fit(&[Arc::from(encode_png(&bigger).unwrap())], false);
        let other = fits.fit(&[colored()], false);
        let letter = Fitted::letter();
        let tiles = [(a, &same_1), (b, &same_2), (c, &other), (d, &letter)];
        let got = look_alikes(&tiles);
        assert_eq!(got, HashSet::from([a, b]));
    }
}
