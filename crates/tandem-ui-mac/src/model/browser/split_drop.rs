//! Splitting with a tab dragged onto the page.
//!
//! Pressing a row shows its tab at once, so by the time a drag reaches the page
//! the tab to split with is no longer the active one. [`Shown`] remembers it
//! from before the press. Until the tab is let go, only which tab is active
//! moves, and [`Browser::show_again`] puts that back.

use tandem_core::TabId;

use super::{Browser, SpaceId};
use crate::UiMacError;
use crate::model::split::{SplitPair, SplitPane};
use crate::model::split_drop::SplitDrop;

/// What a space showed when a row in it was pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    space: SpaceId,
    tab: TabId,
    /// Most recently used first, for Ctrl+Tab.
    recent: Vec<TabId>,
}

impl Browser {
    /// What shows now, to split with or go back to. `None` with no tab showing.
    #[must_use]
    pub fn shown(&self) -> Option<Shown> {
        let space = self.active_space();
        Some(Shown {
            space: space.id(),
            tab: space.active?,
            recent: space.recent.clone(),
        })
    }

    /// True when `shown` is of the space showing now, with its tab still there.
    fn still_there(&self, shown: &Shown) -> bool {
        self.active_space().id() == shown.space && self.shows_in(self.active_space, shown.tab)
    }

    /// The split `shown` was of, if it was one.
    #[must_use]
    pub fn split_shown(&self, shown: &Shown) -> Option<SplitPair> {
        self.space(shown.space)?.split_of(shown.tab)
    }

    /// What dropping `tab` on `pane` of the page `shown` was of shows. `None`
    /// when that changes nothing or the tab cannot go there:
    ///
    /// - The tab that filled the page has nothing to sit beside.
    /// - Two agent tabs never share a page.
    /// - On a split page, the tab takes the pane's place. One already on the
    ///   page trades sides, or stays put over its own pane.
    #[must_use]
    pub fn split_drop(&self, tab: TabId, shown: &Shown, pane: SplitPane) -> Option<SplitDrop> {
        if !self.still_there(shown) || !self.shows_in(self.active_space, tab) {
            return None;
        }
        let beside = |kept: TabId, ratio: Option<f64>| {
            let mut pair = match pane {
                SplitPane::Left => SplitPair::new(tab, kept),
                SplitPane::Right => SplitPair::new(kept, tab),
            };
            if let Some(ratio) = ratio {
                pair.set_ratio(ratio);
            }
            self.can_pair(tab, kept).then_some(pair)
        };
        let split = self.split_shown(shown);
        let pair = match split {
            Some(split) => match split.pane_of(tab) {
                Some(own) if own == pane => None,
                Some(_) => Some(split.swapped()),
                None => beside(split.tab(pane.other()), Some(split.ratio())),
            },
            None => beside(shown.tab, None),
        }?;
        Some(SplitDrop {
            pair,
            pane,
            fresh: split.is_none(),
        })
    }

    /// Makes the tab that stays on the page the active one while a drop is only
    /// looked at. Nothing counts as used, and no split changes.
    pub fn look_at_drop(&mut self, shown: &Shown, drop: &SplitDrop) {
        if self.show_again(shown) {
            self.spaces[self.active_space].active = Some(drop.kept());
        }
    }

    /// Shows what `shown` was of again, as if the row was never pressed. False
    /// if its tab closed or another space shows.
    pub fn show_again(&mut self, shown: &Shown) -> bool {
        if !self.still_there(shown) {
            return false;
        }
        let open = |t: &TabId| self.tabs.contains_key(t);
        let recent = shown.recent.iter().copied().filter(open).collect();
        let space = &mut self.spaces[self.active_space];
        space.active = Some(shown.tab);
        space.recent = recent;
        true
    }

    /// The tab was let go over the page: splits as `drop` says and focuses it.
    pub fn drop_split(&mut self, shown: &Shown, drop: &SplitDrop) -> Result<(), UiMacError> {
        let tab = drop.tab();
        if self.split_drop(tab, shown, drop.pane) != Some(*drop) {
            return Err(UiMacError::NoSplitPartner(tab));
        }
        self.show_again(shown);
        let space = &mut self.spaces[self.active_space];
        space.add_split(drop.pair);
        space.set_active(Some(tab));
        tracing::debug!(%tab, beside = %drop.kept(), "tab dropped into a split");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SplitPane::{Left, Right};

    /// Tabs x, y and z, with x showing.
    fn three() -> (Browser, TabId, TabId, TabId) {
        let mut b = Browser::new("Home");
        let x = b.open_tab("https://a.test/", "A");
        let y = b.open_tab("https://b.test/", "B");
        let z = b.open_tab("https://c.test/", "C");
        b.activate(x).unwrap();
        (b, x, y, z)
    }

    /// Presses the row of `tab`, as the sidebar does. Returns what showed before.
    fn press(b: &mut Browser, tab: TabId) -> Shown {
        let shown = b.shown().unwrap();
        b.activate(tab).unwrap();
        shown
    }

    fn active(b: &Browser) -> TabId {
        b.active_tab().unwrap().id
    }

    #[test]
    fn a_dropped_tab_opens_on_its_side_with_focus() {
        for (pane, left_is_new) in [(Left, true), (Right, false)] {
            let (mut b, x, y, _) = three();
            let shown = press(&mut b, y);
            let drop = b.split_drop(y, &shown, pane).unwrap();
            assert!(drop.fresh);
            assert_eq!((drop.tab(), drop.kept()), (y, x));
            b.look_at_drop(&shown, &drop);
            assert_eq!(active(&b), x);
            assert_eq!(b.active_split(), None, "looking splits nothing");
            b.drop_split(&shown, &drop).unwrap();
            let want = if left_is_new { [y, x] } else { [x, y] };
            assert_eq!(b.active_split().unwrap().tabs(), want);
            assert_eq!(active(&b), y);
        }
    }

    #[test]
    fn going_back_leaves_no_trace() {
        let (mut b, x, y, z) = three();
        let before = b.shown();
        let shown = press(&mut b, z);
        let drop = b.split_drop(z, &shown, Right).unwrap();
        b.look_at_drop(&shown, &drop);
        assert!(b.show_again(&shown));
        assert_eq!(b.shown(), before);
        assert_eq!(active(&b), x);
        assert!(b.active_space().splits().is_empty());
        // Ctrl+Tab still goes where it went before the press.
        assert_eq!(b.cycle_recent(true), Some(z));
        assert_eq!(b.cycle_recent(true), Some(y));
    }

    #[test]
    fn the_tab_showing_has_nothing_to_sit_beside() {
        let (mut b, x, ..) = three();
        let shown = press(&mut b, x);
        assert_eq!(b.split_drop(x, &shown, Left), None);
        assert_eq!(b.split_drop(x, &shown, Right), None);
        assert_eq!(Browser::new("Home").shown(), None);
    }

    #[test]
    fn on_a_split_page_the_tab_takes_that_pane() {
        let (mut b, x, y, z) = three();
        b.split(x, y).unwrap();
        b.set_split_ratio(x, 0.3).unwrap();
        let shown = press(&mut b, z);
        // Over the focused pane, the other tab is the one that stays.
        let drop = b.split_drop(z, &shown, Left).unwrap();
        assert!(!drop.fresh);
        assert_eq!(drop.pair.tabs(), [z, y]);
        assert!((drop.pair.ratio() - 0.3).abs() < 1e-9);
        b.look_at_drop(&shown, &drop);
        assert_eq!(active(&b), y);
        b.drop_split(&shown, &drop).unwrap();
        assert_eq!(b.active_split(), Some(drop.pair));
        assert_eq!(active(&b), z);
        // The tab it took the place of stays open on its own.
        assert!(b.tab(x).is_some());
        assert_eq!(b.split_of(x), None);
    }

    #[test]
    fn a_tab_on_the_split_page_trades_sides() {
        let (mut b, x, y, _) = three();
        b.split(x, y).unwrap();
        let shown = press(&mut b, y);
        assert_eq!(b.split_drop(y, &shown, Right), None, "its own pane");
        let drop = b.split_drop(y, &shown, Left).unwrap();
        assert_eq!(drop.pair.tabs(), [y, x]);
        b.drop_split(&shown, &drop).unwrap();
        assert_eq!(b.active_split().unwrap().tabs(), [y, x]);
        assert_eq!(b.active_space().splits().len(), 1);
    }

    #[test]
    fn a_tab_split_elsewhere_leaves_that_split() {
        let (mut b, x, y, z) = three();
        b.split(y, z).unwrap();
        b.activate(x).unwrap();
        let shown = press(&mut b, y);
        let drop = b.split_drop(y, &shown, Right).unwrap();
        assert!(drop.fresh);
        b.look_at_drop(&shown, &drop);
        assert!(b.split_of(z).is_some(), "kept until the drop");
        b.drop_split(&shown, &drop).unwrap();
        assert_eq!(b.split_of(z), None);
        assert_eq!(b.active_split().unwrap().tabs(), [x, y]);
    }

    #[test]
    fn essentials_and_pinned_tabs_split_and_keep_their_place() {
        let (mut b, x, y, z) = three();
        b.add_essential(y, 0).unwrap();
        b.set_pinned(z, true).unwrap();
        b.activate(x).unwrap();
        for tab in [y, z] {
            let place = b.position(tab);
            let shown = press(&mut b, tab);
            let drop = b.split_drop(tab, &shown, Right).unwrap();
            b.drop_split(&shown, &drop).unwrap();
            assert_eq!(b.position(tab), place);
            assert_eq!(b.active_split().unwrap().right(), tab);
            b.unsplit(tab);
            b.activate(x).unwrap();
        }
    }

    #[test]
    fn an_agent_tab_splits_with_yours_but_not_with_another() {
        let (mut b, x, ..) = three();
        let one = b.open_agent_tab("claude", "https://d.test/", "");
        let two = b.open_agent_tab("claude", "https://e.test/", "");
        b.activate(x).unwrap();
        let shown = press(&mut b, one);
        assert!(b.split_drop(one, &shown, Left).is_some());
        let shown = press(&mut b, two);
        assert_eq!(b.split_drop(two, &shown, Left), None);
    }

    #[test]
    fn a_page_that_closed_or_a_space_that_changed_takes_no_drop() {
        let (mut b, x, y, z) = three();
        let shown = press(&mut b, y);
        let drop = b.split_drop(y, &shown, Left).unwrap();
        let mut other = b.clone();
        b.close_tab(x).unwrap();
        assert_eq!(b.split_drop(y, &shown, Left), None);
        assert!(b.drop_split(&shown, &drop).is_err());
        assert!(!b.show_again(&shown));
        assert_eq!(active(&b), y);

        other.close_tab(z).unwrap();
        other.add_space("Work");
        other.switch_space(1);
        assert_eq!(other.split_drop(y, &shown, Left), None);
        assert!(!other.show_again(&shown));
    }
}
