//! Seen frames: the picture of a page as it first shows, kept by address, so a
//! page the human opens again shows at once while it loads. Which frames are
//! kept, which one a navigation may show, and when they go. Plain data. Behind
//! `TANDEM_SEEN_FRAMES`.
//!
//! A last frame ([`super::last_frame`]) belongs to a tab and shows where the
//! human left it. A seen frame belongs to an address and shows the top of the
//! page, as a fresh visit opens it, so it is kept only from a page scrolled to
//! the top. It follows the same privacy rules: memory only, never in a private
//! window, never from a page an agent drives, a `no-store` page or a page with
//! a secret field in use, and it goes at a sign-out on its site, when history
//! is cleared, under memory pressure and [`MAX_AGE`] after it was taken. A
//! frame shows only in the profile it was taken in, and only in a page view of
//! the same width and appearance, so it never stands in for a page laid out
//! differently.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

use url::Url;

use super::last_frame::{is_sign_out, site_of};

/// The most frames kept. The newest stay. At about 100 KB each, the cap keeps
/// them near 2.4 MB.
pub const MAX_FRAMES: usize = 24;

/// How long a frame is kept after it was taken, as for last frames.
pub const MAX_AGE: Duration = super::last_frame::MAX_AGE;

/// A page loaded again within this of its frame is not captured again, so a
/// reload or a quick return does not pay for a second capture.
pub const FRESH_FOR: Duration = Duration::from_secs(60);

/// How far the page view's width may differ from the frame's, in points, before
/// the page would lay out differently.
const WIDTH_SLACK: f64 = 2.0;

/// A frame as taken.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// The picture.
    pub jpeg: Vec<u8>,
    /// The page view's width when it was taken, in points. The picture may be
    /// narrower, without the scroll bar.
    pub width: f64,
    /// The page view's height when it was taken.
    pub height: f64,
    /// The page view was in dark mode.
    pub dark: bool,
}

/// Where a frame would show: the page view's size in points, and its
/// appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The page view's width.
    pub width: f64,
    /// The page view's height.
    pub height: f64,
    /// The page view is in dark mode.
    pub dark: bool,
}

impl Seen {
    /// True when the frame can stand in for the page at `place`: taken in a view
    /// of the same width and appearance, and at least as tall. A taller frame is
    /// cut at the bottom, as the page would be.
    #[must_use]
    pub fn fits(&self, place: Place) -> bool {
        self.dark == place.dark
            && (self.width - place.width).abs() <= WIDTH_SLACK
            && self.height + WIDTH_SLACK >= place.height
    }
}

/// A kept frame.
#[derive(Debug)]
struct Kept {
    seen: Seen,
    /// The site the page was on, for a sign-out there.
    site: Option<String>,
    /// When it was taken.
    at: Instant,
}

/// The kept frames, one per profile and address. `P` names a profile.
#[derive(Debug)]
pub struct SeenFrames<P> {
    frames: HashMap<(P, String), Kept>,
}

impl<P> Default for SeenFrames<P> {
    fn default() -> Self {
        Self {
            frames: HashMap::new(),
        }
    }
}

impl<P: Eq + Hash + Clone> SeenFrames<P> {
    /// True when a page at `url` in `profile` is worth capturing now: a web
    /// page with no frame taken in the last [`FRESH_FOR`].
    #[must_use]
    pub fn wants(&self, profile: &P, url: &str, now: Instant) -> bool {
        let Some(key) = key_of(url) else { return false };
        self.frames
            .get(&(profile.clone(), key))
            .is_none_or(|kept| now.saturating_duration_since(kept.at) >= FRESH_FOR)
    }

    /// Keeps `seen` as the frame of `url` in `profile`, taken at `now`. Drops the
    /// oldest frames past [`MAX_FRAMES`].
    pub fn keep(&mut self, profile: &P, url: &str, seen: Seen, now: Instant) {
        let Some(key) = key_of(url) else { return };
        let site = site_of(url);
        self.frames.insert(
            (profile.clone(), key),
            Kept {
                seen,
                site,
                at: now,
            },
        );
        while self.frames.len() > MAX_FRAMES {
            let oldest = self
                .frames
                .iter()
                .min_by_key(|(_, kept)| kept.at)
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break };
            self.frames.remove(&oldest);
        }
    }

    /// The frame to show while `url` loads in `profile` at `place`, if one is
    /// young enough and fits. It stays kept for the next visit.
    #[must_use]
    pub fn find(&self, profile: &P, url: &str, place: Place, now: Instant) -> Option<&Seen> {
        let kept = self.frames.get(&(profile.clone(), key_of(url)?))?;
        (now.saturating_duration_since(kept.at) < MAX_AGE && kept.seen.fits(place))
            .then_some(&kept.seen)
    }

    /// Drops every frame: history was cleared, or memory runs short.
    pub fn forget_all(&mut self) {
        self.frames.clear();
    }

    /// A page went to `url`. If that signs out, drops every frame of its site.
    /// Returns how many went.
    pub fn navigated(&mut self, url: &str) -> usize {
        if !is_sign_out(url) {
            return 0;
        }
        let Some(site) = site_of(url) else { return 0 };
        let before = self.frames.len();
        self.frames
            .retain(|_, kept| kept.site.as_deref() != Some(site.as_str()));
        before - self.frames.len()
    }

    /// Drops frames older than [`MAX_AGE`]. Returns how many went.
    pub fn expire(&mut self, now: Instant) -> usize {
        let before = self.frames.len();
        self.frames
            .retain(|_, kept| now.saturating_duration_since(kept.at) < MAX_AGE);
        before - self.frames.len()
    }

    /// How many frames are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// True when no frame is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The bytes the kept frames hold.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.frames.values().map(|kept| kept.seen.jpeg.len()).sum()
    }
}

/// The address a frame is kept under: a web page's URL without its fragment,
/// since a fragment only scrolls. `None` for anything else.
#[must_use]
pub fn key_of(url: &str) -> Option<String> {
    let mut url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place {
        width: 1280.0,
        height: 800.0,
        dark: false,
    };

    fn seen(byte: u8) -> Seen {
        Seen {
            jpeg: vec![byte],
            width: 1280.0,
            height: 800.0,
            dark: false,
        }
    }

    #[test]
    fn a_frame_shows_on_every_visit_while_young() {
        let now = Instant::now();
        let mut frames = SeenFrames::<u8>::default();
        frames.keep(&0, "https://a.example/news", seen(1), now);
        assert!(
            frames
                .find(&0, "https://a.example/news", PLACE, now)
                .is_some()
        );
        assert!(
            frames
                .find(&0, "https://a.example/news", PLACE, now)
                .is_some()
        );
        assert!(
            frames
                .find(&0, "https://a.example/news#top", PLACE, now)
                .is_some()
        );
        assert!(
            frames
                .find(&0, "https://a.example/news?p=2", PLACE, now)
                .is_none()
        );
        assert!(
            frames
                .find(&0, "https://a.example/news", PLACE, now + MAX_AGE)
                .is_none()
        );
    }

    #[test]
    fn a_frame_shows_only_in_its_own_profile() {
        let now = Instant::now();
        let mut frames = SeenFrames::<u8>::default();
        frames.keep(&0, "https://mail.example/", seen(1), now);
        assert!(
            frames
                .find(&1, "https://mail.example/", PLACE, now)
                .is_none()
        );
    }

    #[test]
    fn a_frame_shows_only_where_the_page_would_look_the_same() {
        let s = seen(1);
        assert!(s.fits(PLACE));
        assert!(s.fits(Place {
            width: 1281.5,
            ..PLACE
        }));
        assert!(!s.fits(Place {
            width: 1200.0,
            ..PLACE
        }));
        assert!(!s.fits(Place {
            dark: true,
            ..PLACE
        }));
        // A shorter view cuts the picture, a taller one would show a gap.
        assert!(s.fits(Place {
            height: 700.0,
            ..PLACE
        }));
        assert!(!s.fits(Place {
            height: 900.0,
            ..PLACE
        }));
    }

    #[test]
    fn only_web_pages_are_kept() {
        let now = Instant::now();
        let mut frames = SeenFrames::<u8>::default();
        assert!(!frames.wants(&0, "about:blank", now));
        assert!(!frames.wants(&0, "tandem://settings", now));
        frames.keep(&0, "about:blank", seen(1), now);
        assert!(frames.is_empty());
    }

    #[test]
    fn a_fresh_frame_is_not_captured_again() {
        let now = Instant::now();
        let mut frames = SeenFrames::<u8>::default();
        assert!(frames.wants(&0, "https://a.example/", now));
        frames.keep(&0, "https://a.example/", seen(1), now);
        assert!(!frames.wants(&0, "https://a.example/", now));
        assert!(frames.wants(&0, "https://a.example/", now + FRESH_FOR));
        assert!(frames.wants(&1, "https://a.example/", now));
    }

    #[test]
    fn only_the_newest_frames_are_kept() {
        let now = Instant::now();
        let mut frames = SeenFrames::<u8>::default();
        for n in 0..MAX_FRAMES + 3 {
            let at = now + Duration::from_secs(n as u64);
            frames.keep(&0, &format!("https://a.example/{n}"), seen(0), at);
        }
        assert_eq!(frames.len(), MAX_FRAMES);
        assert_eq!(frames.bytes(), MAX_FRAMES);
        assert!(frames.find(&0, "https://a.example/0", PLACE, now).is_none());
        assert!(frames.find(&0, "https://a.example/3", PLACE, now).is_some());
    }

    #[test]
    fn a_sign_out_drops_every_frame_of_its_site() {
        let now = Instant::now();
        let mut frames = SeenFrames::<u8>::default();
        frames.keep(&0, "https://mail.example.com/inbox", seen(1), now);
        frames.keep(&0, "https://other.org/", seen(1), now);
        assert_eq!(frames.navigated("https://example.com/news"), 0);
        assert_eq!(frames.navigated("https://accounts.example.com/logout"), 1);
        assert_eq!(frames.len(), 1);
    }

    #[test]
    fn old_frames_expire_and_all_can_go() {
        let now = Instant::now();
        let mut frames = SeenFrames::<u8>::default();
        frames.keep(&0, "https://a.example/", seen(1), now);
        frames.keep(
            &0,
            "https://b.example/",
            seen(1),
            now + Duration::from_secs(60),
        );
        assert_eq!(frames.expire(now + MAX_AGE), 1);
        frames.forget_all();
        assert!(frames.is_empty());
    }
}
