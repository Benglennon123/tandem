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

    #[test]
    fn kinds_have_titles() {
        assert!(WindowKind::Private.is_private());
        assert!(!WindowKind::default().is_private());
        assert_eq!(WindowKind::Private.title(), "Private window");
    }
}
