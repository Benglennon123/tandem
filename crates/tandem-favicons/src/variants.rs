//! Picking a site's icon for light tiles and for dark ones.
//!
//! Many sites ship a dark mode icon. Others ship a black glyph as their favicon
//! and a colored touch icon beside it. This picks, from a site's candidates, the
//! icon that reads best on each appearance's tile, so the chrome rarely has to
//! tint or plate one. Downloads go through a closure, so this is pure and the
//! tests need no network.

use std::sync::Arc;

use url::Url;

use crate::image::sniff;
use crate::legibility::reads_on;
use crate::parse::{Candidate, Scheme};
use crate::pixels::{Rgb, decode};

/// The tile colors an icon sits on in each appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tiles {
    /// The light tile.
    pub light: Rgb,
    /// The dark tile.
    pub dark: Rgb,
}

/// A site's icon, and its dark mode icon when that is a different one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteIcon {
    /// The icon for light tiles, and for dark ones when `dark` is `None`.
    pub icon: Arc<[u8]>,
    /// The icon for dark tiles.
    pub dark: Option<Arc<[u8]>>,
}

impl SiteIcon {
    /// An icon for both appearances.
    #[must_use]
    pub fn single(icon: Arc<[u8]>) -> Self {
        Self { icon, dark: None }
    }

    /// The icon for an appearance.
    #[must_use]
    pub fn for_dark(&self, dark: bool) -> &Arc<[u8]> {
        match (&self.dark, dark) {
            (Some(d), true) => d,
            _ => &self.icon,
        }
    }
}

/// What [`pick`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    /// The icons, if any candidate was one.
    pub icon: Option<SiteIcon>,
    /// True when any download got an answer, so the site was reached.
    pub reached: bool,
}

/// Picks a site's icons from `candidates`, best first, downloading at most
/// `budget` of them with `get`. `get` answers `None` when a download fails.
///
/// For each appearance, an icon declared for it comes first, then one for
/// either. When that does not read on the appearance's tile, the other
/// candidates are tried for one that does.
#[must_use]
pub fn pick(
    candidates: &[Candidate],
    tiles: &Tiles,
    budget: usize,
    mut get: impl FnMut(&Url) -> Option<Vec<u8>>,
) -> Picked {
    let mut tried: Vec<Option<Option<Arc<[u8]>>>> = vec![None; candidates.len()];
    let mut reached = false;
    let mut spent = 0;
    // The icon at candidate `i`, downloading it once if the budget allows.
    let mut icon_at = |i: usize| -> Option<Arc<[u8]>> {
        if tried[i].is_none() {
            if spent >= budget {
                return None;
            }
            spent += 1;
            let body = get(&candidates[i].url);
            reached |= body.is_some();
            let icon = body.filter(|b| sniff(b).is_some()).map(Arc::from);
            tried[i] = Some(icon);
        }
        tried[i].clone().flatten()
    };
    let order = |schemes: &[Scheme]| -> Vec<usize> {
        schemes
            .iter()
            .flat_map(|s| (0..candidates.len()).filter(move |&i| candidates[i].scheme == *s))
            .collect()
    };
    let all: Vec<usize> = (0..candidates.len()).collect();

    let mut light = order(&[Scheme::Light, Scheme::Any])
        .into_iter()
        .find_map(&mut icon_at);
    let mut dark = order(&[Scheme::Dark]).into_iter().find_map(&mut icon_at);
    // The light icon may serve dark tiles too. If not, look for one that does.
    if dark.is_none() && !light.as_ref().is_some_and(|l| reads(l, tiles.dark)) {
        dark = all
            .iter()
            .filter_map(|&i| icon_at(i))
            .find(|icon| reads(icon, tiles.dark));
    }
    if !light.as_ref().is_some_and(|l| reads(l, tiles.light))
        && let Some(better) = order(&[Scheme::Light, Scheme::Any])
            .into_iter()
            .chain(all.iter().copied())
            .filter_map(&mut icon_at)
            .find(|icon| reads(icon, tiles.light))
    {
        // The old light icon is kept for dark tiles if it suits them.
        if dark.is_none() && light.as_ref().is_some_and(|l| reads(l, tiles.dark)) {
            dark = light.take();
        }
        light = Some(better);
    }
    let icon = match (light, dark) {
        (Some(icon), dark) => Some(SiteIcon {
            dark: dark.filter(|d| *d != icon),
            icon,
        }),
        (None, Some(dark)) => Some(SiteIcon::single(dark)),
        (None, None) => None,
    };
    Picked { icon, reached }
}

/// True when `bytes` read on `tile`. Bytes that cannot be decoded are taken to
/// read, since the chrome may still draw them.
fn reads(bytes: &[u8], tile: Rgb) -> bool {
    decode(bytes).is_none_or(|px| reads_on(&px, tile))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::fixtures::*;

    const TILES: Tiles = Tiles {
        light: LIGHT.tile,
        dark: DARK.tile,
    };

    fn cand(path: &str, scheme: Scheme) -> Candidate {
        Candidate {
            url: Url::parse(&format!("https://a.test/{path}")).unwrap(),
            scheme,
        }
    }

    /// A fake site: path to body. Missing paths fail.
    fn site(files: &[(&str, Vec<u8>)]) -> impl FnMut(&Url) -> Option<Vec<u8>> + use<> {
        let files: HashMap<String, Vec<u8>> = files
            .iter()
            .map(|(p, b)| (format!("/{p}"), b.clone()))
            .collect();
        move |url| files.get(url.path()).cloned()
    }

    #[test]
    fn a_declared_dark_icon_is_kept_for_dark_tiles() {
        let (black, white) = (png(&black_glyph()), png(&white_glyph()));
        let cands = [
            cand("favicon.png", Scheme::Any),
            cand("favicon-dark.png", Scheme::Dark),
        ];
        let got = pick(
            &cands,
            &TILES,
            6,
            site(&[
                ("favicon.png", black.clone()),
                ("favicon-dark.png", white.clone()),
            ]),
        );
        let icon = got.icon.unwrap();
        assert_eq!(&*icon.icon, &black[..]);
        assert_eq!(icon.dark.as_deref(), Some(&white[..]));
        assert_eq!(&**icon.for_dark(true), &white[..]);
        assert_eq!(&**icon.for_dark(false), &black[..]);
    }

    #[test]
    fn a_colored_touch_icon_stands_in_for_a_black_glyph_on_dark() {
        let (black, colored) = (png(&black_glyph()), png(&colored_icon()));
        let cands = [
            cand("favicon.png", Scheme::Any),
            cand("touch.png", Scheme::Any),
        ];
        let got = pick(
            &cands,
            &TILES,
            6,
            site(&[
                ("favicon.png", black.clone()),
                ("touch.png", colored.clone()),
            ]),
        );
        let icon = got.icon.unwrap();
        assert_eq!(&*icon.icon, &black[..]);
        assert_eq!(icon.dark.as_deref(), Some(&colored[..]));
    }

    #[test]
    fn a_white_glyph_gives_way_on_light_and_keeps_dark() {
        let (white, black) = (png(&white_glyph()), png(&black_glyph()));
        let cands = [cand("w.png", Scheme::Any), cand("b.png", Scheme::Any)];
        let got = pick(
            &cands,
            &TILES,
            6,
            site(&[("w.png", white.clone()), ("b.png", black.clone())]),
        );
        let icon = got.icon.unwrap();
        assert_eq!(&*icon.icon, &black[..]);
        assert_eq!(icon.dark.as_deref(), Some(&white[..]));
    }

    #[test]
    fn an_icon_that_reads_everywhere_needs_no_second_download() {
        let colored = png(&colored_icon());
        let cands = [cand("c.png", Scheme::Any), cand("other.png", Scheme::Any)];
        let mut asked = Vec::new();
        let mut files = site(&[("c.png", colored.clone())]);
        let got = pick(&cands, &TILES, 6, |u| {
            asked.push(u.path().to_owned());
            files(u)
        });
        assert_eq!(got.icon, Some(SiteIcon::single(Arc::from(colored))));
        assert_eq!(asked, ["/c.png"]);
    }

    #[test]
    fn a_black_glyph_alone_is_kept_for_the_chrome_to_tint() {
        let black = png(&black_glyph());
        let cands = [cand("favicon.ico", Scheme::Any)];
        let got = pick(&cands, &TILES, 6, site(&[("favicon.ico", black.clone())]));
        assert_eq!(got.icon, Some(SiteIcon::single(Arc::from(black))));
        assert!(got.reached);
    }

    #[test]
    fn pages_failures_and_the_budget() {
        let cands = [
            cand("a.png", Scheme::Any),
            cand("b.png", Scheme::Any),
            cand("c.png", Scheme::Any),
        ];
        let html = b"<!doctype html>".to_vec();
        let got = pick(&cands, &TILES, 6, site(&[("a.png", html)]));
        assert_eq!(
            got,
            Picked {
                icon: None,
                reached: true
            }
        );
        let got = pick(&cands, &TILES, 6, site(&[]));
        assert!(!got.reached);
        let colored = png(&colored_icon());
        let got = pick(&cands, &TILES, 2, site(&[("c.png", colored)]));
        assert_eq!(got.icon, None, "c.png is past the budget");
    }

    #[test]
    fn only_a_dark_icon_serves_both() {
        let white = png(&white_glyph());
        let cands = [cand("d.png", Scheme::Dark)];
        let got = pick(&cands, &TILES, 6, site(&[("d.png", white.clone())]));
        assert_eq!(got.icon, Some(SiteIcon::single(Arc::from(white))));
    }
}
