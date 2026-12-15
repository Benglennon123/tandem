//! Last frames: the picture of a page that shows at once when its unloaded tab
//! loads again. Which frames are kept, for how long, when they are dropped, and
//! how the picture shows while the live page loads behind it. Plain data. See
//!
//! A frame is a picture of a page the human left, so it may show a balance, a
//! mail or a one-time code. It lives in memory only, never on disk, and goes at
//! the first of: the tab shows live again or closes, the space moves to another
//! profile, history is cleared, memory runs short, a sign-out on its site, or
//! [`max_age_for`] the unload time after it was taken. Only the [`MAX_FRAMES`]
//! newest are kept.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use tandem_core::TabId;
use url::Url;

/// The most frames kept. The newest stay. At about 100 KB each, the cap keeps
/// them near a megabyte, and it bounds how many old pictures sit in memory.
pub const MAX_FRAMES: usize = 12;

/// How long a frame is kept after its tab left the screen, at the default
/// unload time. Three times the default time before a hidden tab unloads, so
/// the frame is there for the usual return. See [`max_age_for`].
pub const MAX_AGE: Duration = Duration::from_secs(30 * 60);

/// The longest a frame is kept, whatever the unload time, so a picture hours
/// old never shows.
pub const LONGEST_AGE: Duration = Duration::from_secs(2 * 60 * 60);

/// How long a frame is kept when hidden tabs unload `after` off screen: three
/// times that, between [`MAX_AGE`] and [`LONGEST_AGE`]. A frame kept for less
/// than the unload time would be gone before its tab unloads, and never show.
#[must_use]
pub fn max_age_for(after: Option<Duration>) -> Duration {
    after.map_or(MAX_AGE, |after| {
        after.saturating_mul(3).clamp(MAX_AGE, LONGEST_AGE)
    })
}

/// How long the picture shows as it was before it dims, so it cannot pass for
/// the live page when the page is slow.
pub const STALE_AFTER: Duration = Duration::from_millis(1500);

/// How long the picture shows at most. After this the page sheet shows until
/// the live page paints, as for any tab that loads.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(6);

/// How the picture over a loading tab should look, by how long it has shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The picture as it was taken.
    Fresh,
    /// Dimmed into the page sheet: the live page is late.
    Stale,
    /// Gone. The page sheet shows until the live page paints.
    Gone,
}

impl Look {
    /// The look after the picture has shown for `shown`.
    #[must_use]
    pub fn after(shown: Duration) -> Self {
        if shown >= GIVE_UP_AFTER {
            Self::Gone
        } else if shown >= STALE_AFTER {
            Self::Stale
        } else {
            Self::Fresh
        }
    }
}

/// A kept frame.
#[derive(Debug)]
struct Kept {
    jpeg: Vec<u8>,
    /// The site the page was on, for a sign-out there.
    site: Option<String>,
    /// When the tab left the screen.
    at: Instant,
}

/// The kept frames, one per tab at most.
#[derive(Debug)]
pub struct LastFrames {
    frames: HashMap<TabId, Kept>,
    /// How long a frame is kept after its tab left the screen.
    max_age: Duration,
}

impl Default for LastFrames {
    fn default() -> Self {
        Self {
            frames: HashMap::new(),
            max_age: MAX_AGE,
        }
    }
}

impl LastFrames {
    /// Keeps frames for as long as hidden tabs that unload `after` off screen
    /// need, see [`max_age_for`].
    pub fn set_unload_after(&mut self, after: Option<Duration>) {
        self.max_age = max_age_for(after);
    }

    /// Keeps `jpeg` as `tab`'s frame, taken from a page at `url` at `now`. Drops
    /// the oldest frames past [`MAX_FRAMES`].
    pub fn keep(&mut self, tab: TabId, jpeg: Vec<u8>, url: &str, now: Instant) {
        let site = site_of(url);
        self.frames.insert(
            tab,
            Kept {
                jpeg,
                site,
                at: now,
            },
        );
        while self.frames.len() > MAX_FRAMES {
            let oldest = self
                .frames
                .iter()
                .min_by_key(|(_, kept)| kept.at)
                .map(|(tab, _)| *tab);
            let Some(oldest) = oldest else { break };
            self.frames.remove(&oldest);
        }
    }

    /// `tab`'s frame, unless it is older than the keep time, kept until the tab
    /// shows live.
    /// A tab loaded ahead on hover may unload again unopened and needs it then.
    #[must_use]
    pub fn peek(&self, tab: TabId, now: Instant) -> Option<Vec<u8>> {
        let kept = self.frames.get(&tab)?;
        (now.saturating_duration_since(kept.at) < self.max_age).then(|| kept.jpeg.clone())
    }

    /// True when `tab` has a frame young enough to show, as [`Self::peek`] would.
    #[must_use]
    pub fn has(&self, tab: TabId, now: Instant) -> bool {
        self.frames
            .get(&tab)
            .is_some_and(|kept| now.saturating_duration_since(kept.at) < self.max_age)
    }

    /// Drops `tab`'s frame: it shows live again, closed, or moved profile.
    pub fn forget(&mut self, tab: TabId) {
        self.frames.remove(&tab);
    }

    /// Drops every frame: history was cleared, or memory runs short.
    pub fn forget_all(&mut self) {
        self.frames.clear();
    }

    /// A page went to `url`. If that signs out, drops every frame of its site,
    /// so a signed-in picture never shows after the human signed out. Returns
    /// how many went.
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

    /// Drops frames older than the keep time. Returns how many went.
    pub fn expire(&mut self, now: Instant) -> usize {
        let before = self.frames.len();
        let max_age = self.max_age;
        self.frames
            .retain(|_, kept| now.saturating_duration_since(kept.at) < max_age);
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
        self.frames.values().map(|kept| kept.jpeg.len()).sum()
    }
}

/// The site of a web page, for matching a sign-out: its host without `www.`,
/// and only the last two labels, so `mail.example.com` and
/// `accounts.example.com` match. Over-matching drops more frames, never fewer.
#[must_use]
pub fn site_of(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    let start = labels.len().saturating_sub(2);
    Some(labels[start..].join("."))
}

/// Words in a path or query that mean the page signs the human out.
const SIGN_OUT_WORDS: [&str; 8] = [
    "logout", "log-out", "log_out", "signout", "sign-out", "sign_out", "logoff", "log-off",
];

/// True when going to `url` most likely signs out, such as `/logout` or
/// `/accounts/SignOutOptions`.
#[must_use]
pub fn is_sign_out(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    let rest = format!("{}?{}", url.path(), url.query().unwrap_or_default()).to_ascii_lowercase();
    SIGN_OUT_WORDS.iter().any(|word| rest.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(n: usize) -> Vec<TabId> {
        (0..n).map(|_| TabId::new()).collect()
    }

    #[test]
    fn a_frame_shows_until_the_tab_is_live_and_only_while_young() {
        let now = Instant::now();
        let t = tabs(2);
        let mut frames = LastFrames::default();
        frames.keep(t[1], vec![1], "https://bank.example/", now);
        assert_eq!(frames.peek(t[1], now), Some(vec![1]));
        assert_eq!(frames.peek(t[1], now), Some(vec![1]));
        assert_eq!(frames.peek(t[1], now + MAX_AGE), None);
        frames.forget(t[1]);
        assert_eq!(frames.peek(t[1], now), None);
    }

    #[test]
    fn only_the_newest_frames_are_kept() {
        let now = Instant::now();
        let t = tabs(MAX_FRAMES + 3);
        let mut frames = LastFrames::default();
        for (n, tab) in t.iter().enumerate() {
            let at = now + Duration::from_secs(n as u64);
            frames.keep(*tab, vec![0; 10], "https://a.example/", at);
        }
        assert_eq!(frames.len(), MAX_FRAMES);
        assert_eq!(frames.bytes(), MAX_FRAMES * 10);
        assert!(frames.peek(t[0], now).is_none());
        assert!(frames.peek(t[2], now).is_none());
        assert!(frames.peek(t[3], now).is_some());
    }

    #[test]
    fn old_frames_expire() {
        let now = Instant::now();
        let t = tabs(3);
        let mut frames = LastFrames::default();
        frames.keep(t[1], vec![1], "https://a.example/", now);
        frames.keep(
            t[2],
            vec![1],
            "https://a.example/",
            now + Duration::from_secs(60),
        );
        assert_eq!(frames.expire(now + MAX_AGE), 1);
        assert_eq!(frames.len(), 1);
    }

    #[test]
    fn frames_outlive_the_unload_time() {
        let min = |m: u64| Duration::from_secs(m * 60);
        assert_eq!(max_age_for(None), MAX_AGE);
        assert_eq!(max_age_for(Some(min(10))), min(30));
        assert_eq!(max_age_for(Some(min(5))), MAX_AGE);
        assert_eq!(max_age_for(Some(min(30))), min(90));
        assert_eq!(max_age_for(Some(min(240))), LONGEST_AGE);
    }

    #[test]
    fn a_tab_that_unloads_at_thirty_minutes_still_shows_its_frame() {
        let now = Instant::now();
        let t = tabs(1);
        let mut frames = LastFrames::default();
        frames.set_unload_after(Some(Duration::from_secs(30 * 60)));
        frames.keep(t[0], vec![1], "https://a.example/", now);
        let back = now + Duration::from_secs(45 * 60);
        assert_eq!(frames.expire(back), 0);
        assert_eq!(frames.peek(t[0], back), Some(vec![1]));
        assert_eq!(frames.peek(t[0], now + Duration::from_secs(90 * 60)), None);
    }

    #[test]
    fn a_sign_out_drops_every_frame_of_its_site() {
        let now = Instant::now();
        let t = tabs(4);
        let mut frames = LastFrames::default();
        frames.keep(t[1], vec![1], "https://mail.example.com/inbox", now);
        frames.keep(t[2], vec![1], "https://www.example.com/account", now);
        frames.keep(t[3], vec![1], "https://other.org/", now);
        assert_eq!(frames.navigated("https://example.com/news"), 0);
        assert_eq!(
            frames.navigated("https://accounts.example.com/Logout?continue=x"),
            2
        );
        assert_eq!(frames.len(), 1);
        assert!(frames.peek(t[3], now).is_some());
    }

    #[test]
    fn forgetting_drops_frames() {
        let now = Instant::now();
        let t = tabs(3);
        let mut frames = LastFrames::default();
        frames.keep(t[1], vec![1], "https://a.example/", now);
        frames.keep(t[2], vec![1], "https://b.example/", now);
        frames.forget(t[1]);
        assert_eq!(frames.len(), 1);
        frames.forget_all();
        assert!(frames.is_empty());
    }

    #[test]
    fn sign_outs_are_read_from_the_path_and_query() {
        assert!(is_sign_out("https://example.com/logout"));
        assert!(is_sign_out("https://example.com/user/sign-out"));
        assert!(is_sign_out("https://accounts.google.com/SignOutOptions"));
        assert!(is_sign_out("https://example.com/?action=logoff"));
        assert!(!is_sign_out("https://logout.example.com/"));
        assert!(!is_sign_out("https://example.com/login"));
        assert!(!is_sign_out("not a url"));
    }

    #[test]
    fn sites_keep_the_last_two_labels() {
        assert_eq!(
            site_of("https://mail.google.com/x").as_deref(),
            Some("google.com")
        );
        assert_eq!(
            site_of("http://localhost:8080/").as_deref(),
            Some("localhost")
        );
        assert_eq!(site_of("about:blank"), None);
    }

    #[test]
    fn the_picture_dims_then_goes_while_the_page_is_late() {
        assert_eq!(Look::after(Duration::ZERO), Look::Fresh);
        assert_eq!(Look::after(STALE_AFTER), Look::Stale);
        assert_eq!(Look::after(GIVE_UP_AFTER), Look::Gone);
    }
}
