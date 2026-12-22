//! Quick windows: a link from another app, in a small window of its own.
//!
//! When tandem is the default browser, a link clicked in Slack or Mail opens in a
//! quick window instead of a tab, if the settings say so. Each one owns a [`Tab`]
//! that is in no space, like a Glance's. Closing the window drops that page.
//! "Open in" hands the same tab, with its live page, to a space as a normal tab.
//!
//! A quick window belongs to the normal window that was used last when it opened.
//! It loads in the profile of that window's active space then, and moves to that
//! same space, so the page never has to load again in another profile.

use tandem_core::{SessionId, TabId};

use super::layout::{CONTENT_INSET, Rect};
use super::side_page::{self, PageReport, header_title};
use super::space::SpaceId;
use super::tab::Tab;
use crate::tokens::{quick, space};

/// Longest space name the "Open in" button spells out.
const MAX_SPACE_NAME: usize = 24;
/// Quick windows step down and right this many times, then start over.
const CASCADE_STEPS: usize = 8;

/// One open quick window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickLink {
    /// The page. In no space until it moves into one.
    pub tab: Tab,
    /// The space it moves to as a tab: the one active when it opened.
    pub space: SpaceId,
    /// The profile its page loads in: that space's. `None` is Default.
    pub profile: Option<SessionId>,
    /// The link that opened it, wherever its page went since. A link rule made here
    /// covers this one.
    pub asked: String,
}

impl QuickLink {
    /// The site the bar names: the host, without `www.`.
    #[must_use]
    pub fn host(&self) -> String {
        self.tab.host()
    }

    /// The page title for the bar, or nothing while it matches the host.
    #[must_use]
    pub fn title(&self) -> String {
        header_title(&self.tab)
    }
}

/// A window's quick windows, oldest first.
#[derive(Debug, Clone, Default)]
pub struct QuickLinks {
    open: Vec<QuickLink>,
}

impl QuickLinks {
    /// Opens `url` in a new quick window that moves to `space`, in `profile`.
    /// Returns the new page's tab.
    pub fn open(
        &mut self,
        url: impl Into<String>,
        space: SpaceId,
        profile: Option<SessionId>,
    ) -> TabId {
        let asked = url.into();
        let mut tab = Tab::new(asked.clone(), "");
        tab.nav.loading = true;
        let id = tab.id;
        self.open.push(QuickLink {
            tab,
            space,
            profile,
            asked,
        });
        tracing::debug!(tab = %id, open = self.open.len(), "quick window opened");
        id
    }

    /// The quick window for `tab`.
    #[must_use]
    pub fn get(&self, tab: TabId) -> Option<&QuickLink> {
        self.open.iter().find(|q| q.tab.id == tab)
    }

    /// True when `tab` is a quick window's page.
    #[must_use]
    pub fn holds(&self, tab: TabId) -> bool {
        self.get(tab).is_some()
    }

    /// Every quick window's page, oldest first.
    pub fn tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.open.iter().map(|q| q.tab.id)
    }

    /// Number of quick windows open.
    #[must_use]
    pub fn len(&self) -> usize {
        self.open.len()
    }

    /// True when no quick window is open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Closes the quick window for `tab`. Returns its tab, whose page should be dropped.
    pub fn close(&mut self, tab: TabId) -> Option<TabId> {
        let gone = self.take_out(tab)?.tab.id;
        tracing::debug!(tab = %gone, "quick window closed");
        Some(gone)
    }

    /// Points the quick window for `tab` at another space, which loads in `profile`.
    /// Its page can't change profile, so in another one the link that opened it loads
    /// again, not wherever the wrong sign-ins sent it. False if it is not open.
    pub fn send_to(&mut self, tab: TabId, space: SpaceId, profile: Option<SessionId>) -> bool {
        let Some(link) = self.open.iter_mut().find(|q| q.tab.id == tab) else {
            return false;
        };
        link.space = space;
        if link.profile != profile {
            link.tab.url.clone_from(&link.asked);
        }
        true
    }

    /// Closes the quick window for `tab` to move it into its space. The caller
    /// keeps its page.
    pub fn take(&mut self, tab: TabId) -> Option<QuickLink> {
        let mut link = self.take_out(tab)?;
        link.tab.nav.loading = false;
        tracing::debug!(tab = %tab, "quick window moved into a space");
        Some(link)
    }

    /// Closes every quick window, as their window closes. Returns their tabs.
    pub fn close_all(&mut self) -> Vec<TabId> {
        self.open.drain(..).map(|q| q.tab.id).collect()
    }

    /// Applies a report from a quick window's page. Returns true when its bar
    /// should change. Reports for other tabs are ignored.
    pub fn report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        self.open
            .iter_mut()
            .find(|q| q.tab.id == tab)
            .is_some_and(|q| side_page::apply(&mut q.tab, report))
    }

    fn take_out(&mut self, tab: TabId) -> Option<QuickLink> {
        let index = self.open.iter().position(|q| q.tab.id == tab)?;
        Some(self.open.remove(index))
    }
}

/// The words on the button that moves a quick window into its space.
#[must_use]
pub fn open_label(space: &str) -> String {
    let name = space.trim();
    if name.is_empty() || name.chars().count() > MAX_SPACE_NAME {
        "Open in space".to_owned()
    } else {
        format!("Open in {name}")
    }
}

/// Where a new quick window goes on a screen whose usable area is `screen`,
/// with `open` quick windows already up. Top-left origin, like every model
/// rect. Centered, stepped down and right for each one open, and never larger
/// than the screen allows.
#[must_use]
pub fn window_frame(screen: Rect, open: usize) -> Rect {
    let margin = space::S48;
    let width = quick::WIDTH
        .min(screen.width - 2.0 * margin)
        .max(quick::MIN_WIDTH);
    let height = quick::HEIGHT
        .min(screen.height - 2.0 * margin)
        .max(quick::MIN_HEIGHT);
    #[allow(clippy::cast_precision_loss)]
    let step = (open % CASCADE_STEPS) as f64 * quick::CASCADE;
    let x = screen.x + (screen.width - width) / 2.0 + step;
    let y = screen.y + (screen.height - height) / 2.0 + step;
    // Keep the whole window on the screen, even after the steps.
    let x = x.min(screen.x + screen.width - width).max(screen.x);
    let y = y.min(screen.y + screen.height - height).max(screen.y);
    Rect::new(x, y, width, height)
}

/// Where everything sits in a quick window, in its content view's coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickLayout {
    /// The bar across the top, behind the traffic lights.
    pub bar: Rect,
    /// The host, in `ink`.
    pub host: Rect,
    /// The page title, in `ink-2`.
    pub title: Rect,
    /// The "Open in" button.
    pub open: Rect,
    /// The button that makes a link rule, at the bar's right end.
    pub rule: Rect,
    /// The page sheet, inset from the window's edges like the main window's.
    pub sheet: Rect,
}

/// Lays out a quick window `width` by `height`. `host_width` and `open_width`
/// are the widths the host and the button's words need. `rules` makes room for the
/// button that makes a link rule.
#[must_use]
pub fn layout(
    width: f64,
    height: f64,
    host_width: f64,
    open_width: f64,
    rules: bool,
) -> QuickLayout {
    let bar = Rect::new(0.0, 0.0, width, quick::BAR);
    let rule_width = if rules { quick::RULE } else { 0.0 };
    let rule_x = width - space::S12 - rule_width;
    let rule = Rect::new(rule_x, 0.0, rule_width, quick::BAR);
    let open_x = (rule_x - open_width).max(quick::LIGHTS);
    let open = Rect::new(open_x, 0.0, open_width, quick::BAR);
    let room = (open_x - space::S12 - quick::LIGHTS).max(0.0);
    let host_w = host_width.min(room);
    let host = Rect::new(quick::LIGHTS, 0.0, host_w, quick::BAR);
    let title_x = quick::LIGHTS + host_w + space::S8;
    let title = Rect::new(
        title_x,
        0.0,
        (open_x - space::S12 - title_x).max(0.0),
        quick::BAR,
    );
    let sheet = Rect::new(
        CONTENT_INSET,
        quick::BAR,
        (width - 2.0 * CONTENT_INSET).max(0.0),
        (height - quick::BAR - CONTENT_INSET).max(0.0),
    );
    QuickLayout {
        bar,
        host,
        title,
        open,
        rule,
        sheet,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Browser, NavState};

    fn space() -> SpaceId {
        Browser::new("Personal").active_space().id()
    }

    #[test]
    fn opening_holds_a_loading_tab_for_its_space_and_profile() {
        let mut links = QuickLinks::default();
        let profile = Some(SessionId::new());
        let tab = links.open("https://www.example.com/a", space(), profile);
        let q = links.get(tab).expect("open");
        assert_eq!(q.tab.url, "https://www.example.com/a");
        assert!(q.tab.nav.loading);
        assert_eq!(q.space, space());
        assert_eq!(q.profile, profile);
        assert_eq!(q.host(), "example.com");
        assert_eq!(q.title(), "");
        assert!(links.holds(tab));
        assert_eq!(links.len(), 1);
    }

    #[test]
    fn each_link_gets_its_own_window() {
        let mut links = QuickLinks::default();
        let a = links.open("https://a.test/", space(), None);
        let b = links.open("https://b.test/", space(), None);
        assert_ne!(a, b);
        assert_eq!(links.tabs().collect::<Vec<_>>(), [a, b]);
        assert_eq!(links.close(a), Some(a));
        assert!(!links.holds(a));
        assert!(links.holds(b));
        assert_eq!(links.close(a), None);
    }

    #[test]
    fn reports_reach_only_their_window() {
        let mut links = QuickLinks::default();
        let a = links.open("https://a.test/", space(), None);
        let b = links.open("https://b.test/", space(), None);
        assert!(links.report(a, PageReport::Title("A page")));
        assert!(!links.report(TabId::new(), PageReport::Title("Nope")));
        assert_eq!(links.get(a).expect("a").title(), "A page");
        assert_eq!(links.get(b).expect("b").tab.title, "");
        assert!(links.report(b, PageReport::Nav(NavState::default())));
        assert!(!links.get(b).expect("b").tab.nav.loading);
    }

    #[test]
    fn taking_hands_over_the_same_tab() {
        let mut links = QuickLinks::default();
        let tab = links.open("https://a.test/", space(), None);
        links.report(tab, PageReport::Title("Page"));
        links.report(tab, PageReport::Favicon(vec![7]));
        let q = links.take(tab).expect("taken");
        assert_eq!(q.tab.id, tab);
        assert_eq!(q.tab.title, "Page");
        assert_eq!(q.tab.favicon.as_deref(), Some(&[7u8][..]));
        assert!(!q.tab.nav.loading);
        assert!(links.is_empty());
        assert!(links.take(tab).is_none());
    }

    #[test]
    fn closing_all_returns_every_page() {
        let mut links = QuickLinks::default();
        let a = links.open("https://a.test/", space(), None);
        let b = links.open("https://b.test/", space(), None);
        assert_eq!(links.close_all(), [a, b]);
        assert!(links.is_empty());
    }

    #[test]
    fn the_button_names_the_space() {
        assert_eq!(open_label("Work"), "Open in Work");
        assert_eq!(open_label("  Personal "), "Open in Personal");
        assert_eq!(open_label(""), "Open in space");
        assert_eq!(open_label(&"x".repeat(40)), "Open in space");
    }

    #[test]
    fn a_new_window_is_centered_and_further_ones_step() {
        let screen = Rect::new(0.0, 25.0, 1728.0, 1080.0);
        let first = window_frame(screen, 0);
        assert!((first.width - quick::WIDTH).abs() < f64::EPSILON);
        assert!((first.height - quick::HEIGHT).abs() < f64::EPSILON);
        assert!((first.x - (1728.0 - quick::WIDTH) / 2.0).abs() < f64::EPSILON);
        assert!((first.y - (25.0 + (1080.0 - quick::HEIGHT) / 2.0)).abs() < f64::EPSILON);
        let second = window_frame(screen, 1);
        assert!((second.x - first.x - quick::CASCADE).abs() < f64::EPSILON);
        assert!((second.y - first.y - quick::CASCADE).abs() < f64::EPSILON);
        assert_eq!(window_frame(screen, CASCADE_STEPS), first);
    }

    #[test]
    fn a_small_screen_gets_a_smaller_window_that_fits() {
        let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
        let frame = window_frame(screen, 7);
        assert!(frame.width <= 800.0 - 2.0 * space::S48);
        assert!(frame.height <= 600.0 - 2.0 * space::S48);
        assert!(frame.x >= 0.0 && frame.x + frame.width <= 800.0);
        assert!(frame.y >= 0.0 && frame.y + frame.height <= 600.0);
        let tiny = window_frame(Rect::new(0.0, 0.0, 300.0, 200.0), 0);
        assert!((tiny.width - quick::MIN_WIDTH).abs() < f64::EPSILON);
        assert!((tiny.height - quick::MIN_HEIGHT).abs() < f64::EPSILON);
    }

    #[test]
    fn the_bar_keeps_the_lights_clear_and_the_button_right() {
        let l = layout(960.0, 720.0, 120.0, 110.0, false);
        assert!((l.bar.height - quick::BAR).abs() < f64::EPSILON);
        assert!((l.host.x - quick::LIGHTS).abs() < f64::EPSILON);
        assert!((l.host.width - 120.0).abs() < f64::EPSILON);
        assert!((l.open.x + l.open.width - (960.0 - space::S12)).abs() < f64::EPSILON);
        assert!((l.title.x - (l.host.x + 120.0 + space::S8)).abs() < f64::EPSILON);
        assert!(l.title.x + l.title.width <= l.open.x);
        assert!((l.sheet.x - CONTENT_INSET).abs() < f64::EPSILON);
        assert!((l.sheet.y - quick::BAR).abs() < f64::EPSILON);
        assert!((l.sheet.height - (720.0 - quick::BAR - CONTENT_INSET)).abs() < f64::EPSILON);
    }

    #[test]
    fn the_rule_button_ends_the_bar_after_open_in() {
        let l = layout(960.0, 720.0, 120.0, 110.0, true);
        assert!((l.rule.width - quick::RULE).abs() < f64::EPSILON);
        assert!((l.rule.x + l.rule.width - (960.0 - space::S12)).abs() < f64::EPSILON);
        assert!((l.open.x + l.open.width - l.rule.x).abs() < f64::EPSILON);
        assert!(l.title.x + l.title.width <= l.open.x);
    }

    #[test]
    fn another_profile_loads_the_link_again() {
        let mut b = Browser::new("Personal");
        let home = b.active_space().id();
        let work = b.new_space("Work");
        let signed_in = b.active_space().profile();
        let mut links = QuickLinks::default();
        let tab = links.open("https://a.test/doc", home, None);
        links.report(tab, PageReport::Url("https://a.test/login"));
        assert!(links.send_to(tab, home, None));
        assert_eq!(
            links.get(tab).expect("open").tab.url,
            "https://a.test/login"
        );
        assert!(links.send_to(tab, work, signed_in));
        let q = links.get(tab).expect("open");
        assert_eq!(q.tab.url, "https://a.test/doc");
        assert_eq!(q.space, work);
        assert_eq!(q.profile, None, "its page was made in Default");
        assert!(!links.send_to(TabId::new(), work, signed_in));
    }

    #[test]
    fn a_long_host_gives_way_to_the_button() {
        let l = layout(480.0, 360.0, 900.0, 110.0, true);
        assert!(l.host.x + l.host.width <= l.open.x);
        assert!(l.title.width >= 0.0);
        let narrow = layout(50.0, 50.0, 10.0, 110.0, true);
        assert!(narrow.sheet.width >= 0.0 && narrow.sheet.height >= 0.0);
        assert!(narrow.title.width >= 0.0);
    }
}
