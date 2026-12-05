//! Which windows are open, which kind each is, and which one the human used last.
//!
//! Every window has its own [`super::Browser`]: its own spaces and tabs. This list
//! only tracks the windows themselves, so the AppKit layer can route new tabs and
//! moves. See ADR 0010 for the window model.
//!
//! Two rules live here because they matter for privacy:
//!
//! - Agent tabs go to the most recently focused normal window, never a private one.
//! - Tabs move only between windows of the same kind. A private tab never becomes
//!   a normal tab, and the other way round.
//!
//! [`first_frame`] picks where the first window opens: where the human left it,
//! or filling the screen on a first launch.

use crate::model::layout::Rect;

/// How much of a saved frame must lie on the screen, each way, for the window to
/// open there again. Less, and the screen it was on is likely gone.
pub const MIN_ON_SCREEN: f64 = 120.0;

/// The frame the first window opens with, in screen points.
///
/// `visible` is the screen less the menu bar and Dock. With no saved frame, as on
/// a first launch, the window fills it: a window, not macOS full screen. A saved
/// frame is kept when enough of it is on screen, moved and shrunk to fit inside.
#[must_use]
pub fn first_frame(saved: Option<Rect>, visible: Rect) -> Rect {
    let Some(saved) = saved.filter(|f| f.width > 0.0 && f.height > 0.0) else {
        return visible;
    };
    let across = (saved.x + saved.width).min(visible.x + visible.width) - saved.x.max(visible.x);
    let down = (saved.y + saved.height).min(visible.y + visible.height) - saved.y.max(visible.y);
    if across < MIN_ON_SCREEN.min(saved.width) || down < MIN_ON_SCREEN.min(saved.height) {
        return visible;
    }
    let width = saved.width.min(visible.width);
    let height = saved.height.min(visible.height);
    Rect::new(
        saved.x.clamp(visible.x, visible.x + visible.width - width),
        saved
            .y
            .clamp(visible.y, visible.y + visible.height - height),
        width,
        height,
    )
}

/// A fixed first window, `WIDTHxHEIGHT` in points, such as `1280x820`. The
/// memory benchmark sets it, so every browser it compares gets the same window.
pub const BENCH_WINDOW_ENV: &str = "TANDEM_BENCH_WINDOW";

/// Set to `1` by the day benchmark, whose runs last minutes. Every window is then
/// fully transparent and lets clicks through, so it never shows over the human's
/// work, however it is ordered or resized. tandem tells Chromium which tab is in
/// front itself, so pages still count as visible.
pub const BENCH_BEHIND_ENV: &str = "TANDEM_BENCH_BEHIND";

/// Whether `value` of [`BENCH_BEHIND_ENV`] turns it on. Only `1` does.
#[must_use]
pub fn bench_behind(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

/// The size in a `1280x820` value, or `None` if it is not two positive numbers.
#[must_use]
pub fn parse_size(value: &str) -> Option<(f64, f64)> {
    let (w, h) = value.trim().split_once('x')?;
    let (w, h) = (w.parse::<f64>().ok()?, h.parse::<f64>().ok()?);
    (w > 0.0 && h > 0.0).then_some((w, h))
}

/// A window of `size` at the top left of `visible`, shrunk to fit inside it.
/// macOS screen coordinates rise upward, so the top is `y + height`.
#[must_use]
pub fn sized_frame((width, height): (f64, f64), visible: Rect) -> Rect {
    let (width, height) = (width.min(visible.width), height.min(visible.height));
    Rect::new(
        visible.x,
        visible.y + visible.height - height,
        width,
        height,
    )
}

/// Identifies one window for as long as the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(u64);

/// Whether a window is a normal window or a private one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowKind {
    /// Shares the profile with agents. Cookies and cache persist.
    #[default]
    Normal,
    /// Keeps nothing on disk and is invisible to agents.
    Private,
}

impl WindowKind {
    /// True for private windows.
    #[must_use]
    pub fn is_private(self) -> bool {
        self == Self::Private
    }

    /// The window title, as the Window menu and Mission Control show it.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Normal => "tandem",
            Self::Private => "Private window",
        }
    }
}

/// The open windows, most recently focused first.
#[derive(Debug, Clone, Default)]
pub struct WindowList {
    /// Most recently focused first.
    order: Vec<(WindowId, WindowKind)>,
    next: u64,
}

impl WindowList {
    /// An empty list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a window and treats it as focused, since a new window opens in front.
    pub fn add(&mut self, kind: WindowKind) -> WindowId {
        let id = WindowId(self.next);
        self.next += 1;
        self.order.insert(0, (id, kind));
        id
    }

    /// Forgets a closed window. Returns its kind if it was open.
    pub fn remove(&mut self, id: WindowId) -> Option<WindowKind> {
        let at = self.order.iter().position(|(w, _)| *w == id)?;
        Some(self.order.remove(at).1)
    }

    /// Records that the human focused a window.
    pub fn focus(&mut self, id: WindowId) {
        if let Some(at) = self.order.iter().position(|(w, _)| *w == id) {
            let entry = self.order.remove(at);
            self.order.insert(0, entry);
        }
    }

    /// The kind of an open window.
    #[must_use]
    pub fn kind(&self, id: WindowId) -> Option<WindowKind> {
        self.order.iter().find(|(w, _)| *w == id).map(|(_, k)| *k)
    }

    /// The window the human used last, of any kind.
    #[must_use]
    pub fn most_recent(&self) -> Option<WindowId> {
        self.order.first().map(|(w, _)| *w)
    }

    /// The most recently focused window of a kind.
    #[must_use]
    pub fn most_recent_of(&self, kind: WindowKind) -> Option<WindowId> {
        self.order.iter().find(|(_, k)| *k == kind).map(|(w, _)| *w)
    }

    /// Where a new agent tab goes: the most recently focused normal window.
    /// Never a private window. `None` if only private windows are open.
    #[must_use]
    pub fn agent_target(&self) -> Option<WindowId> {
        self.most_recent_of(WindowKind::Normal)
    }

    /// True if a tab may move from one window to another: two different open
    /// windows of the same kind.
    #[must_use]
    pub fn can_move(&self, from: WindowId, to: WindowId) -> bool {
        from != to && matches!((self.kind(from), self.kind(to)), (Some(a), Some(b)) if a == b)
    }

    /// Number of open windows of a kind.
    #[must_use]
    pub fn count(&self, kind: WindowKind) -> usize {
        self.order.iter().filter(|(_, k)| *k == kind).count()
    }

    /// Open windows, most recently focused first.
    pub fn ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.order.iter().map(|(w, _)| *w)
    }

    /// True when no window is open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_keeps_bench_windows_behind() {
        assert!(bench_behind(Some("1")));
        assert!(!bench_behind(Some("0")));
        assert!(!bench_behind(None));
    }

    #[test]
    fn a_benchmark_window_has_its_size_at_the_top_left() {
        assert_eq!(parse_size("1280x820"), Some((1280.0, 820.0)));
        assert_eq!(parse_size("1280"), None);
        assert_eq!(parse_size("0x820"), None);
        let visible = Rect::new(0.0, 80.0, 1512.0, 900.0);
        assert_eq!(
            sized_frame((1280.0, 820.0), visible),
            Rect::new(0.0, 160.0, 1280.0, 820.0)
        );
        assert_eq!(
            sized_frame((3000.0, 2000.0), visible),
            Rect::new(0.0, 80.0, 1512.0, 900.0)
        );
    }

    #[test]
    fn focus_order_tracks_the_last_window_used() {
        let mut list = WindowList::new();
        let a = list.add(WindowKind::Normal);
        let b = list.add(WindowKind::Normal);
        assert_eq!(list.most_recent(), Some(b));
        list.focus(a);
        assert_eq!(list.most_recent(), Some(a));
        assert_eq!(list.ids().collect::<Vec<_>>(), vec![a, b]);
        assert_eq!(list.remove(a), Some(WindowKind::Normal));
        assert_eq!(list.most_recent(), Some(b));
        assert_eq!(list.remove(a), None);
        list.remove(b);
        assert!(list.is_empty());
    }

    #[test]
    fn agents_never_target_a_private_window() {
        let mut list = WindowList::new();
        assert_eq!(list.agent_target(), None);
        let normal = list.add(WindowKind::Normal);
        let private = list.add(WindowKind::Private);
        assert_eq!(list.most_recent(), Some(private));
        assert_eq!(list.agent_target(), Some(normal));

        let other = list.add(WindowKind::Normal);
        list.focus(private);
        assert_eq!(list.agent_target(), Some(other));
        list.focus(normal);
        assert_eq!(list.agent_target(), Some(normal));

        list.remove(normal);
        list.remove(other);
        assert_eq!(list.agent_target(), None);
    }

    #[test]
    fn tabs_move_only_between_windows_of_one_kind() {
        let mut list = WindowList::new();
        let a = list.add(WindowKind::Normal);
        let b = list.add(WindowKind::Normal);
        let p = list.add(WindowKind::Private);
        let q = list.add(WindowKind::Private);
        assert!(list.can_move(a, b));
        assert!(list.can_move(p, q));
        assert!(!list.can_move(a, a));
        assert!(!list.can_move(a, p));
        assert!(!list.can_move(q, b));
        list.remove(b);
        assert!(!list.can_move(a, b));
        assert_eq!(list.count(WindowKind::Private), 2);
    }

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 25.0,
        width: 1512.0,
        height: 920.0,
    };

    #[test]
    fn a_first_launch_fills_the_visible_screen() {
        assert_eq!(first_frame(None, SCREEN), SCREEN);
        let empty = Rect::new(10.0, 10.0, 0.0, 0.0);
        assert_eq!(first_frame(Some(empty), SCREEN), SCREEN);
    }

    #[test]
    fn a_saved_frame_on_screen_is_kept() {
        let saved = Rect::new(200.0, 100.0, 900.0, 600.0);
        assert_eq!(first_frame(Some(saved), SCREEN), saved);
    }

    #[test]
    fn a_saved_frame_half_off_screen_is_pulled_in_and_shrunk() {
        let saved = Rect::new(1200.0, 0.0, 2000.0, 700.0);
        let got = first_frame(Some(saved), SCREEN);
        assert_eq!(got, Rect::new(0.0, 25.0, 1512.0, 700.0));
    }

    #[test]
    fn a_frame_from_a_screen_that_is_gone_falls_back() {
        let saved = Rect::new(-1900.0, 0.0, 1800.0, 900.0);
        assert_eq!(first_frame(Some(saved), SCREEN), SCREEN);
    }

    #[test]
    fn kinds_have_titles() {
        assert!(WindowKind::Private.is_private());
        assert!(!WindowKind::default().is_private());
        assert_eq!(WindowKind::Private.title(), "Private window");
    }
}
