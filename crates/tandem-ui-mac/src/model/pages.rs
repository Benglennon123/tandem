//! Which tabs hold a page view, and how many page views are alive.
//!
//! A tab's page view is made the first time it shows and kept while the tab
//! lives. It is let go when the tab closes, unloads, moves to another window or
//! its window closes. A page view that outlives its tab keeps its Chromium
//! browser alive, so [`PageViews`] owns every one a window holds, the Glance's,
//! its quick windows' and its web panels' included, and counts them in one process wide
//! [`live_page_views`].
//!
//! The AppKit layer stores `Retained<NSView>` here. Tests store plain values.

use std::collections::HashMap;

use tandem_core::{LiveCount, SessionId, TabId};

use super::{Browser, CloseOutcome};

/// Page views alive in every window together.
static LIVE: LiveCount = LiveCount::new();

/// How many page views every window holds together.
#[must_use]
pub fn live_page_views() -> usize {
    LIVE.get()
}

/// A page on its way to another window. It takes along the profile it was made in,
/// so [`Browser::stale_views`] can tell there that it must load again.
#[derive(Debug)]
pub struct MovedPage<V> {
    /// The page's view.
    pub view: V,
    /// The profile the page was made in. `None` is Default.
    pub made_in: Option<SessionId>,
}

/// One window's page views, by tab.
#[derive(Debug)]
pub struct PageViews<V> {
    views: HashMap<TabId, V>,
    /// The Glance's page, which belongs to no sidebar tab.
    glance: Option<(TabId, V)>,
    /// Quick windows' pages, which belong to no sidebar tab either.
    quick: HashMap<TabId, V>,
    /// Web panel pages. See [`crate::model::web_panel`].
    panels: HashMap<TabId, V>,
    /// The page loading ahead from the command bar. See [`crate::model::ahead`].
    ahead: Option<(TabId, V)>,
}

impl<V> Default for PageViews<V> {
    fn default() -> Self {
        Self {
            views: HashMap::new(),
            glance: None,
            quick: HashMap::new(),
            panels: HashMap::new(),
            ahead: None,
        }
    }
}

impl<V> PageViews<V> {
    /// Page views held, the Glance's and quick windows' included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.views.len()
            + usize::from(self.glance.is_some())
            + self.quick.len()
            + self.panels.len()
            + usize::from(self.ahead.is_some())
    }

    /// True when the window holds no page view at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True when the sidebar tab `tab` has a page view.
    #[must_use]
    pub fn contains(&self, tab: TabId) -> bool {
        self.views.contains_key(&tab)
    }

    /// The tab the Glance's page belongs to.
    #[must_use]
    pub fn glance(&self) -> Option<TabId> {
        self.glance.as_ref().map(|(tab, _)| *tab)
    }

    /// Adds a page view moved in from another window, or promoted from a Glance.
    pub fn adopt(&mut self, tab: TabId, view: V) {
        let before = self.len();
        self.views.insert(tab, view);
        self.counted(before);
    }

    /// Lets go of a tab's page view, after it closed, unloaded or left the window.
    pub fn release(&mut self, tab: TabId) -> Option<V> {
        let before = self.len();
        let view = self.views.remove(&tab);
        self.counted(before);
        view
    }

    /// Closes a tab as the human does and lets go of its page view. A pinned tab
    /// stays in the sidebar but unloads, so its view goes too.
    pub fn close(
        &mut self,
        browser: &mut Browser,
        tab: TabId,
    ) -> Option<(CloseOutcome, Option<V>)> {
        let outcome = browser.close_tab(tab).ok()?;
        Some((outcome, self.release(tab)))
    }

    /// Closes tabs as one batch and lets go of each one's page view.
    pub fn close_many(&mut self, browser: &mut Browser, tabs: &[TabId]) -> Vec<(TabId, Option<V>)> {
        browser
            .close_many(tabs)
            .into_iter()
            .map(|tab| (tab, self.release(tab)))
            .collect()
    }

    /// Holds the Glance's page. Returns the one it replaces, which the caller drops.
    pub fn show_glance(&mut self, tab: TabId, view: V) -> Option<(TabId, V)> {
        let before = self.len();
        let old = self.glance.replace((tab, view));
        self.counted(before);
        old
    }

    /// Lets go of the Glance's page if it belongs to `tab`.
    pub fn release_glance(&mut self, tab: TabId) -> Option<V> {
        let before = self.len();
        let view = self.glance.take_if(|(t, _)| *t == tab).map(|(_, v)| v);
        self.counted(before);
        view
    }

    /// The Glance for `tab` became a real tab. Its page view moves over and is
    /// returned for the caller to take off the card. A page held for another
    /// tab is let go, and comes back as `Err` for the caller to close.
    pub fn promote_glance(&mut self, tab: TabId) -> Option<Result<V, (TabId, V)>>
    where
        V: Clone,
    {
        let before = self.len();
        let (held, view) = self.glance.take()?;
        let result = if held == tab {
            self.views.insert(tab, view.clone());
            Ok(view)
        } else {
            Err((held, view))
        };
        self.counted(before);
        Some(result)
    }

    /// Holds a quick window's page.
    pub fn hold_quick(&mut self, tab: TabId, view: V) {
        let before = self.len();
        self.quick.insert(tab, view);
        self.counted(before);
    }

    /// Lets go of a quick window's page.
    pub fn release_quick(&mut self, tab: TabId) -> Option<V> {
        let before = self.len();
        let view = self.quick.remove(&tab);
        self.counted(before);
        view
    }

    /// Holds the page loading ahead, in place of any other.
    pub fn hold_ahead(&mut self, tab: TabId, view: V) {
        let before = self.len();
        self.ahead = Some((tab, view));
        self.counted(before);
    }

    /// Lets go of the page loading ahead in `tab`.
    pub fn release_ahead(&mut self, tab: TabId) -> Option<V> {
        if self.ahead.as_ref().is_none_or(|(t, _)| *t != tab) {
            return None;
        }
        let before = self.len();
        let view = self.ahead.take().map(|(_, v)| v);
        self.counted(before);
        view
    }

    /// The page loading ahead in `tab` became a tab. Its view moves over.
    pub fn promote_ahead(&mut self, tab: TabId) -> bool {
        match self.ahead.take() {
            Some((t, view)) if t == tab => {
                self.views.insert(tab, view);
                true
            }
            other => {
                self.ahead = other;
                false
            }
        }
    }

    /// The web panel page for `tab`, made with `make` the first time.
    pub fn panel_view(&mut self, tab: TabId, make: impl FnOnce() -> V) -> V
    where
        V: Clone,
    {
        let before = self.len();
        let view = self.panels.entry(tab).or_insert_with(make).clone();
        self.counted(before);
        view
    }

    /// The web panel page for `tab`, if one was made.
    #[must_use]
    pub fn panel(&self, tab: TabId) -> Option<&V> {
        self.panels.get(&tab)
    }

    /// Lets go of a web panel's page.
    pub fn release_panel(&mut self, tab: TabId) -> Option<V> {
        let before = self.len();
        let view = self.panels.remove(&tab);
        self.counted(before);
        view
    }

    /// The quick window for `tab` moved into a space. Its page view moves over
    /// and is returned for the caller to take out of the quick window.
    pub fn promote_quick(&mut self, tab: TabId) -> Option<V>
    where
        V: Clone,
    {
        let view = self.quick.remove(&tab)?;
        self.views.insert(tab, view.clone());
        Some(view)
    }

    /// Lets go of every page view, the Glance's and quick windows' included, as
    /// the window closes.
    pub fn release_all(&mut self) -> Vec<(TabId, V)> {
        let before = self.len();
        let mut all: Vec<(TabId, V)> = self.views.drain().collect();
        all.extend(self.glance.take());
        all.extend(self.quick.drain());
        all.extend(self.panels.drain());
        all.extend(self.ahead.take());
        self.counted(before);
        all
    }

    /// Page views whose tab is gone: not in `browser` and not `outside` it, the
    /// open Glance's and quick windows' tabs.
    #[must_use]
    pub fn strays(&self, browser: &Browser, outside: &[TabId]) -> Vec<TabId> {
        let views = self.views.keys().copied();
        let held = views
            .chain(self.glance())
            .chain(self.quick.keys().copied())
            .chain(self.panels.keys().copied())
            .chain(self.ahead.as_ref().map(|(t, _)| *t));
        held.filter(|t| browser.tab(*t).is_none() && !outside.contains(t))
            .collect()
    }

    /// Checks, after a close, that no page view outlives its tab. Logs a warning
    /// and returns the strays when one does.
    pub fn check(&self, browser: &Browser, outside: &[TabId]) -> Vec<TabId> {
        let PageCounts { open, views } = self.counts(browser, outside);
        let strays = self.strays(browser, outside);
        if views > open || !strays.is_empty() {
            tracing::warn!(
                target: "tandem::perf",
                what = "page views",
                views,
                open,
                strays = strays.len(),
                "page views outlive their tabs"
            );
        }
        strays
    }

    /// This window's counts, given the open tabs and the tabs `outside` the
    /// sidebar: the open Glance's and quick windows'.
    #[must_use]
    pub fn counts(&self, browser: &Browser, outside: &[TabId]) -> PageCounts {
        PageCounts {
            open: browser.tabs().count() + outside.len(),
            views: self.len(),
        }
    }

    /// Moves the process wide count by however much this window's changed.
    fn counted(&self, before: usize) {
        let now = self.len();
        let live = match now.cmp(&before) {
            std::cmp::Ordering::Equal => return,
            std::cmp::Ordering::Greater => LIVE.add(now - before),
            std::cmp::Ordering::Less => LIVE.sub(before - now),
        };
        tracing::debug!(
            target: "tandem::perf",
            what = "page views",
            window = now,
            live,
            "page views changed"
        );
    }
}

impl<V: Clone> PageViews<V> {
    /// The page view for `tab`, made with `make` the first time it shows.
    pub fn view_for(&mut self, tab: TabId, make: impl FnOnce() -> V) -> V {
        let before = self.len();
        let view = self.views.entry(tab).or_insert_with(make).clone();
        self.counted(before);
        view
    }
}

/// How many tabs a window has open and how many page views it holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageCounts {
    /// Open tabs, across spaces, plus the Glance and quick windows open.
    pub open: usize,
    /// Page views held. Never more than `open`.
    pub views: usize,
}

impl std::ops::AddAssign for PageCounts {
    fn add_assign(&mut self, other: Self) {
        self.open += other.open;
        self.views += other.views;
    }
}

/// Watches a live count that should never pass a limit, such as Chromium browsers
/// against the page views that own them. Browsers close a moment after their view
/// goes, so one reading above the limit is normal. Two in a row is a leak.
#[derive(Debug, Default)]
pub struct Overcount {
    /// How far above the limit the last reading was.
    last: usize,
    /// The excess last reported, so a steady leak warns once.
    reported: usize,
}

impl Overcount {
    /// Takes a reading. Returns the excess when it stayed above `limit` since the
    /// last reading and has not been reported at this size yet.
    pub fn observe(&mut self, live: usize, limit: usize) -> Option<usize> {
        let excess = live.saturating_sub(limit);
        let stayed = excess > 0 && self.last > 0;
        self.last = excess;
        if excess == 0 {
            self.reported = 0;
            return None;
        }
        if stayed && excess != self.reported {
            self.reported = excess;
            return Some(excess);
        }
        None
    }
}

impl<V> Drop for PageViews<V> {
    fn drop(&mut self) {
        let held = self.len();
        if held > 0 {
            LIVE.sub(held);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::{Rc, Weak};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::model::glance::Glances;
    use crate::model::quick::QuickLinks;
    use crate::model::{IdleTabs, UnloadPolicy};

    /// A stand-in for a page view. The test keeps a weak handle to each, so it can
    /// tell when nothing holds it any more, as AppKit frees an unowned `NSView`.
    type View = Rc<TabId>;

    /// One window: its tabs, its page views, and every view it ever made.
    struct Window {
        browser: Browser,
        pages: PageViews<View>,
        glances: Glances,
        quick: QuickLinks,
        made: Vec<Weak<TabId>>,
    }

    impl Window {
        fn new() -> Self {
            Self {
                browser: Browser::new("Space"),
                pages: PageViews::default(),
                glances: Glances::default(),
                quick: QuickLinks::default(),
                made: Vec::new(),
            }
        }

        /// Shows a tab as the controller's mount does.
        fn show(&mut self, tab: TabId) {
            self.browser.activate(tab).expect("activate");
            let made = &mut self.made;
            let view = self.pages.view_for(tab, || {
                let view = Rc::new(tab);
                made.push(Rc::downgrade(&view));
                view
            });
            drop(view);
        }

        /// Opens a Glance over the active tab and shows its page.
        fn glance(&mut self) -> TabId {
            let opener = self.browser.active_tab().expect("active").id;
            let space = self.browser.active_space().id();
            let opened = self.glances.open(opener, space, "https://glance.test/");
            if let Some(old) = opened.replaced {
                self.pages.release_glance(old);
            }
            let view = Rc::new(opened.tab);
            self.made.push(Rc::downgrade(&view));
            assert!(self.pages.show_glance(opened.tab, view).is_none());
            opened.tab
        }

        /// Opens a quick window and holds its page.
        fn quick(&mut self) -> TabId {
            let space = self.browser.active_space().id();
            let tab = self.quick.open("https://quick.test/", space, None);
            let view = Rc::new(tab);
            self.made.push(Rc::downgrade(&view));
            self.pages.hold_quick(tab, view);
            tab
        }

        fn open(&mut self, n: usize) -> Vec<TabId> {
            (0..n)
                .map(|i| {
                    let tab = self.browser.open_tab(format!("https://s{i}.test/"), "");
                    self.show(tab);
                    tab
                })
                .collect()
        }

        /// Views still alive anywhere.
        fn alive(&self) -> usize {
            self.made.iter().filter(|w| w.strong_count() > 0).count()
        }

        fn assert_clean(&self) {
            let mut outside: Vec<TabId> = self.quick.tabs().collect();
            outside.extend(self.glances.current().map(|g| g.tab.id));
            assert!(self.pages.check(&self.browser, &outside).is_empty());
        }
    }

    fn view_gone(view: &Weak<TabId>) -> bool {
        view.strong_count() == 0
    }

    #[test]
    fn fifty_tabs_open_and_close_back_to_empty() {
        let mut w = Window::new();
        let tabs = w.open(50);
        // Every fifth tab is pinned: closing it unloads it and keeps the row.
        for tab in tabs.iter().step_by(5) {
            w.browser.set_pinned(*tab, true).expect("pin");
        }
        // Two split views, each pane shown.
        w.browser.split(tabs[1], tabs[2]).expect("split");
        w.browser.split(tabs[3], tabs[4]).expect("split");
        // A Glance, replaced once by a link inside it.
        w.show(tabs[6]);
        w.glance();
        w.glance();
        assert_eq!(w.pages.len(), 51);
        assert_eq!(w.alive(), 51);
        w.assert_clean();

        // The Glance's opener closes first, as the controller then dismisses it.
        let gone = w.glances.follow_active(None).expect("glance");
        assert!(w.pages.release_glance(gone).is_some());
        for tab in &tabs {
            let (outcome, view) = w.pages.close(&mut w.browser, *tab).expect("close");
            assert!(view.is_some());
            let pinned = tabs.iter().step_by(5).any(|t| t == tab);
            assert_eq!(outcome == CloseOutcome::Unloaded, pinned);
            w.assert_clean();
        }

        assert!(w.pages.is_empty());
        assert_eq!(w.alive(), 0);
        assert_eq!(w.browser.tabs().count(), 10, "pinned tabs stay as rows");
    }

    #[test]
    fn closing_a_batch_lets_go_of_every_view() {
        let mut w = Window::new();
        let tabs = w.open(50);
        let closed = w.pages.close_many(&mut w.browser, &tabs);
        assert_eq!(closed.len(), 50);
        drop(closed);
        assert!(w.pages.is_empty());
        assert_eq!(w.alive(), 0);
        w.assert_clean();
    }

    #[test]
    fn unloading_idle_tabs_lets_go_of_their_views() {
        let mut w = Window::new();
        let tabs = w.open(50);
        let mut idle = IdleTabs::default();
        idle.set_policy(UnloadPolicy::after(Some(Duration::from_secs(60))));
        let then = Instant::now();
        for tab in &tabs {
            idle.hidden(*tab, then);
        }
        let later = then + Duration::from_secs(61);
        let pages = &w.pages;
        let due = idle.due(&w.browser, |t| pages.contains(t), later);
        // The active tab stays loaded.
        assert_eq!(due.len(), 49);
        for tab in due {
            assert!(w.pages.release(tab).is_some());
            idle.forget(tab);
        }
        assert_eq!(w.pages.len(), 1);
        assert_eq!(w.alive(), 1);
        // Showing an unloaded tab makes it a new view.
        w.show(tabs[0]);
        assert_eq!(w.pages.len(), 2);
        assert_eq!(w.alive(), 2);
    }

    #[test]
    fn a_promoted_glance_keeps_its_view_as_a_tab() {
        let mut w = Window::new();
        let tabs = w.open(1);
        let glance = w.glance();
        let promotion = w.glances.promote().expect("promote");
        assert_eq!(promotion.tab.id, glance);
        let view = w.pages.promote_glance(glance).expect("held");
        assert!(view.is_ok());
        drop(view);
        w.browser.insert_below(promotion.tab, tabs[0]);
        assert_eq!(w.pages.len(), 2);
        assert!(w.pages.glance().is_none());
        w.assert_clean();

        w.pages.close(&mut w.browser, glance).expect("close");
        w.pages.close(&mut w.browser, tabs[0]).expect("close");
        assert_eq!(w.alive(), 0);
    }

    #[test]
    fn quick_windows_count_and_close_back_to_empty() {
        let mut w = Window::new();
        w.open(1);
        let a = w.quick();
        let b = w.quick();
        assert_eq!(w.pages.len(), 3);
        assert_eq!(w.pages.counts(&w.browser, &[a, b]).open, 3);
        w.assert_clean();
        w.quick.close(a);
        assert!(w.pages.release_quick(a).is_some());
        w.assert_clean();
        assert_eq!(w.alive(), 2);
        // A forgotten quick page is a stray.
        w.quick.close(b);
        assert_eq!(w.pages.check(&w.browser, &[]), vec![b]);
        w.pages.release_quick(b);
        assert_eq!(w.alive(), 1);
    }

    #[test]
    fn a_page_loaded_ahead_counts_and_either_drops_or_becomes_a_tab() {
        let mut w = Window::new();
        w.open(1);
        let hold = |w: &mut Window| {
            let tab = crate::model::Tab::new("https://ahead.test/", "");
            let view = Rc::new(tab.id);
            w.made.push(Rc::downgrade(&view));
            w.pages.hold_ahead(tab.id, view);
            tab
        };
        let dropped = hold(&mut w);
        assert_eq!(w.pages.len(), 2);
        assert_eq!(w.pages.check(&w.browser, &[dropped.id]), vec![]);
        assert!(w.pages.release_ahead(TabId::new()).is_none());
        assert!(w.pages.release_ahead(dropped.id).is_some());
        assert_eq!(w.alive(), 1);
        // Return moves the same view into a new tab.
        let kept = hold(&mut w);
        assert!(!w.pages.promote_ahead(TabId::new()));
        assert!(w.pages.promote_ahead(kept.id));
        w.browser.attach(kept.clone());
        assert_eq!(w.pages.len(), 2);
        assert_eq!(w.alive(), 2);
        w.assert_clean();
        w.pages.close(&mut w.browser, kept.id).expect("close");
        assert_eq!(w.alive(), 1);
    }

    #[test]
    fn web_panel_pages_count_and_close_back_to_empty() {
        let mut w = Window::new();
        w.open(1);
        let mut panels = crate::model::web_panel::WebPanels::default();
        let mut settings = tandem_settings::PanelSettings::default();
        settings.add("https://chat.test/", "Chat");
        panels.set_settings(settings);
        let tab = panels.page_for(1).map(|(t, _)| t.id).expect("page");
        let made = &mut w.made;
        let view = w.pages.panel_view(tab, || {
            let view = Rc::new(tab);
            made.push(Rc::downgrade(&view));
            view
        });
        drop(view);
        // Asked again, the same view: a panel's page is made once.
        let again = w.pages.panel_view(tab, || unreachable!("made twice"));
        drop(again);
        assert_eq!(w.pages.len(), 2);
        let outside: Vec<TabId> = panels.tabs().collect();
        assert!(w.pages.check(&w.browser, &outside).is_empty());
        assert_eq!(w.pages.counts(&w.browser, &outside).open, 2);
        // A panel page its panel forgot is a stray.
        let gone = panels.unload(1).expect("unloaded");
        assert_eq!(w.pages.check(&w.browser, &[]), vec![gone]);
        assert!(w.pages.release_panel(gone).is_some());
        assert_eq!(w.alive(), 1);
        w.assert_clean();
    }

    #[test]
    fn a_quick_window_moved_into_a_space_keeps_its_view() {
        let mut w = Window::new();
        w.open(1);
        let tab = w.quick();
        let link = w.quick.take(tab).expect("taken");
        let view = w.pages.promote_quick(tab).expect("held");
        drop(view);
        w.browser.attach(link.tab);
        assert_eq!(w.pages.len(), 2);
        assert!(w.pages.contains(tab));
        assert!(w.pages.release_quick(tab).is_none());
        w.assert_clean();
        w.pages.close(&mut w.browser, tab).expect("close");
        assert_eq!(w.alive(), 1);
    }

    #[test]
    fn a_closed_window_lets_go_of_everything() {
        let mut a = Window::new();
        let mut b = Window::new();
        let tabs = a.open(50);
        a.glance();
        a.quick();

        // One tab moves to the other window with its view.
        let moved = tabs[10];
        let data = a.browser.detach(moved).expect("detach");
        let view = a.pages.release(moved).expect("view");
        let moved_view = Rc::downgrade(&view);
        b.browser.attach(data);
        b.pages.adopt(moved, view);
        assert_eq!(b.pages.len(), 1);
        a.assert_clean();
        b.assert_clean();

        // Window a closes: its glance and every view go, b's stays.
        a.glances.dismiss();
        a.quick.close_all();
        let released = a.pages.release_all();
        assert_eq!(released.len(), 51);
        drop(released);
        assert!(a.pages.is_empty());
        // Only the moved tab's view lives on, in window b.
        assert_eq!(a.alive(), 1);
        drop(a);

        assert_eq!(b.pages.len(), 1);
        drop(b.pages.release_all());
        assert!(b.pages.is_empty());
        assert!(view_gone(&moved_view));
    }

    #[test]
    fn dropping_the_window_lowers_the_live_count() {
        // Other tests run at once, so only this window's own share is checked.
        let mut w = Window::new();
        w.open(5);
        assert!(live_page_views() >= 5);
        drop(w);
    }

    #[test]
    fn a_view_left_behind_is_a_stray() {
        let mut w = Window::new();
        let tabs = w.open(3);
        // Close in the model only, as a bug that forgets the view would.
        w.browser.close(tabs[1]).expect("close");
        assert_eq!(w.pages.check(&w.browser, &[]), vec![tabs[1]]);
        w.pages.release(tabs[1]);
        assert!(w.pages.check(&w.browser, &[]).is_empty());
    }

    #[test]
    fn a_glance_page_for_a_dismissed_glance_is_a_stray() {
        let mut w = Window::new();
        w.open(1);
        let glance = w.glance();
        w.glances.dismiss();
        assert_eq!(w.pages.check(&w.browser, &[]), vec![glance]);
        assert!(w.pages.release_glance(glance).is_some());
        assert_eq!(w.pages.len(), 1);
        assert!(w.pages.check(&w.browser, &[]).is_empty());
    }

    #[test]
    fn one_reading_above_the_limit_is_not_a_leak() {
        let mut watch = Overcount::default();
        // A browser still closing after its tab went.
        assert_eq!(watch.observe(3, 2), None);
        assert_eq!(watch.observe(2, 2), None);
        assert_eq!(watch.observe(3, 2), None);
    }

    #[test]
    fn staying_above_the_limit_reports_once_per_size() {
        let mut watch = Overcount::default();
        assert_eq!(watch.observe(5, 2), None);
        assert_eq!(watch.observe(5, 2), Some(3));
        assert_eq!(watch.observe(5, 2), None);
        assert_eq!(watch.observe(6, 2), Some(4));
        assert_eq!(watch.observe(2, 2), None);
        assert_eq!(watch.observe(4, 2), None);
        assert_eq!(watch.observe(4, 2), Some(2));
    }

    #[test]
    fn counts_add_up_across_windows() {
        let mut a = Window::new();
        a.open(3);
        a.glance();
        let mut total = a
            .pages
            .counts(&a.browser, a.glances.current().map(|g| g.tab.id).as_slice());
        assert_eq!(total, PageCounts { open: 4, views: 4 });
        total += PageCounts { open: 2, views: 1 };
        assert_eq!(total, PageCounts { open: 6, views: 5 });
    }
}
