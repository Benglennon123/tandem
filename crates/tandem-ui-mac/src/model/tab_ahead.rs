//! Getting a sidebar row's page ready while the pointer rests on it. See ADR
//! 0070.
//!
//! A tab that unloaded loads again when the human returns to it, about 100 ms
//! before its live page paints. The pointer gives warning: it rests on the row
//! before the press. Once it has rested [`REST`], the tab loads again hidden,
//! so the press shows a page that already painted. One tab loads ahead at a
//! time. A tab loaded this way and not opened unloads again [`KEEP`] after the
//! pointer left its row, or as soon as another row loads ahead.
//!
//! A row of the Closed panel has no tab to load: its tab closed. After the same
//! rest its site's connection warms, so the reopen skips the lookup and the
//! handshake.

use std::time::{Duration, Instant};

use tandem_core::TabId;
use url::Url;

/// How long the pointer rests on a row before its tab loads again. The same
/// rest that prerenders a link on hover (ADR 0064).
pub const REST: Duration = Duration::from_millis(120);

/// How long a tab loaded ahead and never opened stays loaded after the pointer
/// left its row.
pub const KEEP: Duration = Duration::from_secs(10);

/// What the chrome should do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Load the unloaded tab again, hidden.
    Load(TabId),
    /// Unload the tab loaded ahead: it was never opened.
    Unload(TabId),
    /// Warm the site of this closed tab's row.
    Warm(TabId),
}

/// The tab loaded ahead, until it opens or unloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Loaded {
    tab: TabId,
    /// When the pointer left its row, if it has.
    left: Option<Instant>,
}

/// One window's loading of unloaded tabs ahead.
#[derive(Debug, Default)]
pub struct TabAhead {
    /// The unloaded tab under the pointer, and since when.
    aim: Option<(TabId, Instant)>,
    loaded: Option<Loaded>,
    /// The Closed panel's row under the pointer, and since when.
    closed_aim: Option<(TabId, Instant)>,
    /// The closed row warmed last, so resting on it again warms nothing.
    warmed: Option<TabId>,
}

impl TabAhead {
    /// The pointer is over `row` now: the row's tab if it is a tab and its page
    /// could load ahead, else `None`. `unloaded` says whether that tab has no
    /// page now.
    pub fn hover(&mut self, row: Option<TabId>, unloaded: bool, now: Instant) {
        if let Some(loaded) = &mut self.loaded {
            if row == Some(loaded.tab) {
                loaded.left = None;
            } else if loaded.left.is_none() {
                loaded.left = Some(now);
            }
        }
        let aim = row.filter(|_| unloaded);
        if self.aim.map(|(t, _)| t) != aim {
            self.aim = aim.map(|t| (t, now));
        }
    }

    /// The pointer is over `row` of the Closed panel now, or over none.
    pub fn hover_closed(&mut self, row: Option<TabId>, now: Instant) {
        let row = row.filter(|t| self.warmed != Some(*t));
        if self.closed_aim.map(|(t, _)| t) != row {
            self.closed_aim = row.map(|t| (t, now));
        }
    }

    /// Runs the clock: what is due at `now`.
    pub fn tick(&mut self, now: Instant) -> Vec<Step> {
        let mut steps = Vec::new();
        if let Some((tab, since)) = self.closed_aim
            && now.saturating_duration_since(since) >= REST
        {
            self.closed_aim = None;
            self.warmed = Some(tab);
            steps.push(Step::Warm(tab));
        }
        if let Some((tab, since)) = self.aim
            && now.saturating_duration_since(since) >= REST
        {
            self.aim = None;
            if let Some(old) = self.loaded.take() {
                steps.push(Step::Unload(old.tab));
            }
            self.loaded = Some(Loaded { tab, left: None });
            steps.push(Step::Load(tab));
        }
        if let Some(loaded) = self.loaded
            && loaded
                .left
                .is_some_and(|left| now.saturating_duration_since(left) >= KEEP)
        {
            self.loaded = None;
            steps.push(Step::Unload(loaded.tab));
        }
        steps
    }

    /// When the clock should run next, if anything waits.
    #[must_use]
    pub fn next_tick(&self, now: Instant) -> Option<Duration> {
        let aim = self.aim.map(|(_, since)| since + REST);
        let closed = self.closed_aim.map(|(_, since)| since + REST);
        let keep = self.loaded.and_then(|l| l.left).map(|left| left + KEEP);
        [aim, closed, keep]
            .into_iter()
            .flatten()
            .min()
            .map(|at| at.saturating_duration_since(now))
    }

    /// `tab` came on screen, or closed: it is no longer this module's to unload.
    pub fn done_with(&mut self, tab: TabId) {
        if self.loaded.is_some_and(|l| l.tab == tab) {
            self.loaded = None;
        }
        if self.aim.is_some_and(|(t, _)| t == tab) {
            self.aim = None;
        }
    }

    /// The tab loaded ahead and not yet opened, if any.
    #[must_use]
    pub fn loaded(&self) -> Option<TabId> {
        self.loaded.map(|l| l.tab)
    }
}

/// The origin to warm for `url`, as `scheme://host[:port]/`: only `http` and
/// `https` pages have one.
#[must_use]
pub fn warm_origin(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{}://{host}{port}/", parsed.scheme()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_rest_on_an_unloaded_row_loads_its_tab() {
        let (mut ahead, t0, tab) = (TabAhead::default(), Instant::now(), TabId::new());
        ahead.hover(Some(tab), true, t0);
        assert_eq!(ahead.next_tick(t0), Some(REST));
        assert!(ahead.tick(t0 + ms(100)).is_empty());
        assert_eq!(ahead.tick(t0 + REST), vec![Step::Load(tab)]);
        assert_eq!(ahead.loaded(), Some(tab));
        assert!(ahead.tick(t0 + ms(500)).is_empty());
    }

    #[test]
    fn a_loaded_row_or_a_pass_over_loads_nothing() {
        let (mut ahead, t0) = (TabAhead::default(), Instant::now());
        let (a, b) = (TabId::new(), TabId::new());
        ahead.hover(Some(a), false, t0);
        assert!(ahead.tick(t0 + REST).is_empty());
        ahead.hover(Some(b), true, t0 + ms(10));
        ahead.hover(None, false, t0 + ms(60));
        assert!(ahead.tick(t0 + ms(400)).is_empty());
        assert_eq!(ahead.next_tick(t0 + ms(400)), None);
    }

    #[test]
    fn moving_to_another_row_starts_the_rest_again() {
        let (mut ahead, t0) = (TabAhead::default(), Instant::now());
        let (a, b) = (TabId::new(), TabId::new());
        ahead.hover(Some(a), true, t0);
        ahead.hover(Some(b), true, t0 + ms(100));
        assert!(ahead.tick(t0 + ms(150)).is_empty());
        assert_eq!(ahead.tick(t0 + ms(220)), vec![Step::Load(b)]);
    }

    #[test]
    fn a_tab_never_opened_unloads_after_the_pointer_leaves() {
        let (mut ahead, t0, tab) = (TabAhead::default(), Instant::now(), TabId::new());
        ahead.hover(Some(tab), true, t0);
        ahead.tick(t0 + REST);
        // Back on the row, now loaded: it stays.
        ahead.hover(None, false, t0 + ms(200));
        ahead.hover(Some(tab), false, t0 + ms(300));
        assert!(ahead.tick(t0 + ms(300) + KEEP).is_empty());
        ahead.hover(None, false, t0 + ms(400));
        assert_eq!(ahead.next_tick(t0 + ms(400)), Some(KEEP));
        assert_eq!(ahead.tick(t0 + ms(400) + KEEP), vec![Step::Unload(tab)]);
        assert_eq!(ahead.loaded(), None);
    }

    #[test]
    fn one_tab_loads_ahead_at_a_time() {
        let (mut ahead, t0) = (TabAhead::default(), Instant::now());
        let (a, b) = (TabId::new(), TabId::new());
        ahead.hover(Some(a), true, t0);
        ahead.tick(t0 + REST);
        ahead.hover(Some(b), true, t0 + ms(200));
        assert_eq!(
            ahead.tick(t0 + ms(200) + REST),
            vec![Step::Unload(a), Step::Load(b)]
        );
    }

    #[test]
    fn an_opened_tab_is_left_alone() {
        let (mut ahead, t0, tab) = (TabAhead::default(), Instant::now(), TabId::new());
        ahead.hover(Some(tab), true, t0);
        ahead.tick(t0 + REST);
        ahead.done_with(tab);
        ahead.hover(None, false, t0 + ms(200));
        assert!(ahead.tick(t0 + ms(200) + KEEP).is_empty());
        // Pressed before the rest ran out: nothing loads after.
        let other = TabId::new();
        ahead.hover(Some(other), true, t0);
        ahead.done_with(other);
        assert!(ahead.tick(t0 + REST).is_empty());
    }

    #[test]
    fn a_rest_on_a_closed_row_warms_its_site_once() {
        let (mut ahead, t0, tab) = (TabAhead::default(), Instant::now(), TabId::new());
        ahead.hover_closed(Some(tab), t0);
        assert_eq!(ahead.next_tick(t0), Some(REST));
        assert!(ahead.tick(t0 + ms(100)).is_empty());
        assert_eq!(ahead.tick(t0 + REST), vec![Step::Warm(tab)]);
        // Off and back on: the connection is already warm.
        ahead.hover_closed(None, t0 + ms(200));
        ahead.hover_closed(Some(tab), t0 + ms(300));
        assert!(ahead.tick(t0 + ms(300) + REST).is_empty());
        assert_eq!(ahead.next_tick(t0 + ms(300)), None);
    }

    #[test]
    fn a_pass_over_closed_rows_warms_nothing() {
        let (mut ahead, t0) = (TabAhead::default(), Instant::now());
        ahead.hover_closed(Some(TabId::new()), t0);
        ahead.hover_closed(Some(TabId::new()), t0 + ms(40));
        ahead.hover_closed(None, t0 + ms(80));
        assert!(ahead.tick(t0 + ms(400)).is_empty());
    }

    #[test]
    fn only_web_pages_have_an_origin_to_warm() {
        assert_eq!(
            warm_origin("https://example.com/a?b").as_deref(),
            Some("https://example.com/")
        );
        assert_eq!(
            warm_origin("http://localhost:8080/x").as_deref(),
            Some("http://localhost:8080/")
        );
        assert_eq!(warm_origin("tandem://settings"), None);
        assert_eq!(warm_origin("file:///tmp/a.html"), None);
    }
}
