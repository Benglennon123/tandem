//! Holding a dragged tab still over another row. Over a tab, the hold arms a
//! new folder that letting go makes. Over a folded folder, the hold opens it.
//!
//! Only the middle of a row takes a hold, so its edges still aim for the gaps
//! between rows and reordering works as before.

use tandem_core::TabId;

use super::{SidebarItem, SpaceLayout};
use crate::model::browser::FolderId;

/// How long a dragged tab rests over a row before the hold takes, in seconds.
pub const HOLD_SECS: f64 = 0.5;

/// Share of a row's height, at each edge, left to the gaps between rows.
const EDGE: f64 = 0.25;

/// What a hold rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldTarget {
    /// Another tab. Letting go makes a folder of the two.
    Tab(TabId),
    /// A folder header. The hold opens it if folded.
    Folder(FolderId),
}

impl SpaceLayout {
    /// The row a dragged `item` would hold over at `x`, `y`: a tab or folder
    /// row other than its own, with the point in the middle of the row. In the
    /// tab strip the dragged tab stays in its row, so only `x` counts.
    #[must_use]
    pub fn hold_target(&self, x: f64, y: f64, dragged: SidebarItem) -> Option<HoldTarget> {
        let across = self.is_across();
        // Rows scrolled out of the list hold nothing.
        let in_list = self.in_list(x, y);
        let (_, (item, rect)) = self.items.iter().enumerate().find(|(n, (i, r))| {
            *i != dragged
                && (in_list || *n < self.fixed)
                && (r.contains(x, y) || (across && x >= r.x && x < r.max_x()))
        })?;
        let (at, start, size) = if across {
            (x, rect.x, rect.width)
        } else {
            (y, rect.y, rect.height)
        };
        let edge = size * EDGE;
        if at < start + edge || at > start + size - edge {
            return None;
        }
        match item {
            SidebarItem::Tab(t) => Some(HoldTarget::Tab(*t)),
            SidebarItem::Folder(f) => Some(HoldTarget::Folder(*f)),
            _ => None,
        }
    }
}

/// A hold in progress. The AppKit layer runs the clock: it starts a timer for
/// each new aim and reports back with the generation it was given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hold {
    target: Option<HoldTarget>,
    armed: bool,
    generation: u64,
}

impl Hold {
    /// Aims at `target`. Returns the generation to time a new hold with, when
    /// the aim moved to a new target. Any other move leaves the hold alone.
    pub fn aim(&mut self, target: Option<HoldTarget>) -> Option<u64> {
        if target == self.target {
            return None;
        }
        self.target = target;
        self.armed = false;
        self.generation += 1;
        target.map(|_| self.generation)
    }

    /// The timer for `generation` ran out. Arms the hold and returns its target,
    /// unless the aim moved since or it is armed already.
    pub fn fire(&mut self, generation: u64) -> Option<HoldTarget> {
        if generation != self.generation || self.armed {
            return None;
        }
        self.armed = self.target.is_some();
        self.target
    }

    /// The target of an armed hold.
    #[must_use]
    pub fn armed(&self) -> Option<HoldTarget> {
        self.target.filter(|_| self.armed)
    }

    /// Drops the hold, so a stale timer does nothing.
    pub fn reset(&mut self) {
        self.aim(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;
    use crate::model::layout::layout_space;

    #[test]
    fn only_the_middle_of_another_row_takes_a_hold() {
        let mut b = Browser::default();
        let a = b.open_tab("https://a.test/", "");
        let c = b.open_tab("https://c.test/", "");
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let row = l.rect_of(SidebarItem::Tab(c)).unwrap();
        let (x, mid) = row.center();
        assert_eq!(
            l.hold_target(x, mid, SidebarItem::Tab(a)),
            Some(HoldTarget::Tab(c))
        );
        assert_eq!(l.hold_target(x, row.y + 1.0, SidebarItem::Tab(a)), None);
        assert_eq!(
            l.hold_target(x, mid, SidebarItem::Tab(c)),
            None,
            "not itself"
        );
    }

    #[test]
    fn in_the_strip_the_middle_of_a_tab_takes_a_hold_at_any_height() {
        let mut b = Browser::default();
        let a = b.open_tab("https://a.test/", "");
        let c = b.open_tab("https://c.test/", "");
        let l = crate::model::layout::layout_strip(
            b.active_space(),
            b.essentials(),
            1000.0,
            20.0,
            None,
        );
        let tab = l.rect_of(SidebarItem::Tab(c)).unwrap();
        let (mid, _) = tab.center();
        assert_eq!(
            l.hold_target(mid, tab.max_y() + 30.0, SidebarItem::Tab(a)),
            Some(HoldTarget::Tab(c))
        );
        assert_eq!(l.hold_target(tab.x + 1.0, 20.0, SidebarItem::Tab(a)), None);
    }

    #[test]
    fn a_hold_arms_once_and_only_for_its_own_aim() {
        let mut h = Hold::default();
        let t = HoldTarget::Tab(TabId::new());
        let first = h.aim(Some(t)).unwrap();
        assert_eq!(h.aim(Some(t)), None, "same aim keeps its clock");
        assert_eq!(h.armed(), None);
        assert_eq!(h.fire(first), Some(t));
        assert_eq!(h.armed(), Some(t));
        assert_eq!(h.fire(first), None, "fires once");

        let other = HoldTarget::Tab(TabId::new());
        let second = h.aim(Some(other)).unwrap();
        assert_eq!(h.armed(), None, "moving off disarms");
        assert_eq!(h.fire(first), None, "a stale timer does nothing");
        h.reset();
        assert_eq!(h.fire(second), None);
    }
}
