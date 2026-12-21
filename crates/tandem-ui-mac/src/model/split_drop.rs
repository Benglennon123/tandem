//! Dragging a tab onto the page: which side it aims at, what letting go would
//! make, and where the page and the empty pane sit while they slide.
//!
//! [`SplitAim`] follows the pointer. The [`Browser`](super::Browser) turns a pane
//! into a [`SplitDrop`], or into nothing when the tab cannot go there. The AppKit
//! layer opens an empty pane where the tab would land, sliding the page through
//! the frames of [`SplitPhase`].

use super::layout::Rect;
use super::split::{SPLIT_DIVIDER, SplitLayout, SplitPair, SplitPane};
use crate::tokens::split::{EDGE, PANE_MIN, REACH, SLACK};
use tandem_core::TabId;

/// What a held tab is over, in window points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropArea {
    /// The page sheet.
    pub page: Rect,
    /// The sidebar, or the tab strip. It may float over the page.
    pub sidebar: Rect,
    /// Where the rule between the panes is, on a page already split.
    pub rule: Option<f64>,
}

impl DropArea {
    /// The left and right ends of the page, without what a floating sidebar covers.
    fn open_page(&self) -> (f64, f64) {
        let (p, s) = (self.page, self.sidebar);
        if s.width >= p.width {
            // The tab strip lies across the top.
            (p.x, p.max_x())
        } else if s.x <= p.x {
            (p.x.max(s.max_x()), p.max_x())
        } else {
            (p.x, p.max_x().min(s.x))
        }
    }

    /// The pane at `x`, given the one that is `held` open. A whole page opens
    /// only near its sides. A split page is all panes.
    fn pane_at(&self, x: f64, held: Option<SplitPane>) -> Option<SplitPane> {
        let slack = |pane| if held == Some(pane) { SLACK } else { 0.0 };
        if let Some(rule) = self.rule {
            let rule = rule + slack(SplitPane::Left) - slack(SplitPane::Right);
            return Some(if x < rule {
                SplitPane::Left
            } else {
                SplitPane::Right
            });
        }
        let (left, right) = self.open_page();
        let band = self.page.width * EDGE;
        if x < left + band + slack(SplitPane::Left) {
            Some(SplitPane::Left)
        } else if x > right - band - slack(SplitPane::Right) {
            Some(SplitPane::Right)
        } else {
            None
        }
    }
}

/// Where a held tab aims, from one pointer move to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SplitAim {
    out: bool,
    pane: Option<SplitPane>,
}

impl SplitAim {
    /// Follows the pointer to `x`, `y`. The tab leaves the list once it is
    /// `split-reach` past the sidebar, and joins it again over the sidebar.
    pub fn follow(&mut self, area: &DropArea, x: f64, y: f64) {
        let s = area.sidebar;
        let near = Rect::new(
            s.x - REACH,
            s.y - REACH,
            s.width + 2.0 * REACH,
            s.height + 2.0 * REACH,
        );
        self.out = if self.out {
            !s.contains(x, y)
        } else {
            !near.contains(x, y)
        };
        self.pane = (self.out && area.page.contains(x, y))
            .then(|| area.pane_at(x, self.pane))
            .flatten();
    }

    /// True while the tab is out of the list, over the page or past it.
    #[must_use]
    pub fn is_out(&self) -> bool {
        self.out
    }

    /// The pane the pointer opens, if it is over one side of the page.
    #[must_use]
    pub fn pane(&self) -> Option<SplitPane> {
        self.pane
    }
}

/// What letting go of a tab over the page makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitDrop {
    /// Both tabs, with the held one in `pane`.
    pub pair: SplitPair,
    /// The pane the held tab opens in.
    pub pane: SplitPane,
    /// The page was whole, so it makes room. False when it was split already.
    pub fresh: bool,
}

impl SplitDrop {
    /// The held tab.
    #[must_use]
    pub fn tab(&self) -> TabId {
        self.pair.tab(self.pane)
    }

    /// The tab that stays on the page, beside the held one.
    #[must_use]
    pub fn kept(&self) -> TabId {
        self.pair.tab(self.pane.other())
    }

    /// True when a page `width` wide has room for both panes. A page already
    /// split has shown that it does.
    #[must_use]
    pub fn fits(&self, width: f64) -> bool {
        let l = SplitLayout::new(width, 0.0, self.pair.ratio());
        !self.fresh || l.left.width.min(l.right.width) >= PANE_MIN
    }
}

/// How far a split opening on a whole page has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitPhase {
    /// The page is whole and the new pane waits past its edge.
    Shut,
    /// The panes are in place, and the page that made room still has its full
    /// width, running on past the sheet. So the slide only moves it.
    Wide,
    /// Every page has its pane's size.
    Open,
}

impl SplitPhase {
    /// Where the panes sit in this phase, with the new pane on the `opening`
    /// side of a sheet that `open` lays out.
    #[must_use]
    pub fn frames(self, open: SplitLayout, opening: SplitPane) -> SplitLayout {
        if self == Self::Open {
            return open;
        }
        let width = open.right.max_x();
        let mut l = open;
        match opening {
            // The page slides right to make room. Shut, all of it sits further left.
            SplitPane::Left => {
                l.right.width = width;
                if self == Self::Shut {
                    let dx = -l.right.x;
                    l.left = l.left.offset(dx, 0.0);
                    l.divider = l.divider.offset(dx, 0.0);
                    l.right = l.right.offset(dx, 0.0);
                }
            }
            // The page holds still and the new pane slides in over it.
            SplitPane::Right => {
                l.left.width = width;
                if self == Self::Shut {
                    let dx = width - l.divider.x;
                    l.divider = l.divider.offset(dx, 0.0);
                    l.right = Rect::new(
                        width + SPLIT_DIVIDER,
                        l.right.y,
                        l.right.width,
                        l.right.height,
                    );
                }
            }
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1240 wide window with the sidebar on the left.
    fn area() -> DropArea {
        DropArea {
            page: Rect::new(240.0, 8.0, 1000.0, 784.0),
            sidebar: Rect::new(0.0, 0.0, 240.0, 800.0),
            rule: None,
        }
    }

    fn at(aim: &mut SplitAim, area: &DropArea, x: f64, y: f64) -> Option<SplitPane> {
        aim.follow(area, x, y);
        aim.pane()
    }

    #[test]
    fn a_loose_reorder_stays_in_the_list() {
        let (mut aim, a) = (SplitAim::default(), area());
        assert_eq!(at(&mut aim, &a, 100.0, 300.0), None);
        assert_eq!(at(&mut aim, &a, 240.0 + REACH - 1.0, 300.0), None);
        assert!(!aim.is_out());
        assert_eq!(
            at(&mut aim, &a, 240.0 + REACH + 1.0, 300.0),
            Some(SplitPane::Left)
        );
        // Once out it stays out until it is over the sidebar again.
        assert_eq!(at(&mut aim, &a, 242.0, 300.0), Some(SplitPane::Left));
        assert_eq!(at(&mut aim, &a, 238.0, 300.0), None);
        assert!(!aim.is_out());
    }

    #[test]
    fn only_the_sides_of_a_whole_page_open_a_pane() {
        let (mut aim, a) = (SplitAim::default(), area());
        assert_eq!(at(&mut aim, &a, 489.0, 300.0), Some(SplitPane::Left));
        // It holds on a little, then the middle opens nothing.
        assert_eq!(at(&mut aim, &a, 510.0, 300.0), Some(SplitPane::Left));
        assert_eq!(at(&mut aim, &a, 515.0, 300.0), None);
        assert_eq!(at(&mut aim, &a, 510.0, 300.0), None);
        assert!(aim.is_out());
        assert_eq!(at(&mut aim, &a, 989.0, 300.0), None);
        assert_eq!(at(&mut aim, &a, 991.0, 300.0), Some(SplitPane::Right));
        assert_eq!(at(&mut aim, &a, 970.0, 300.0), Some(SplitPane::Right));
        assert_eq!(at(&mut aim, &a, 960.0, 300.0), None);
    }

    #[test]
    fn a_split_page_is_all_panes() {
        let split = DropArea {
            rule: Some(740.0),
            ..area()
        };
        let mut aim = SplitAim::default();
        assert_eq!(at(&mut aim, &split, 739.0, 300.0), Some(SplitPane::Left));
        assert_eq!(at(&mut aim, &split, 750.0, 300.0), Some(SplitPane::Left));
        assert_eq!(at(&mut aim, &split, 765.0, 300.0), Some(SplitPane::Right));
        assert_eq!(at(&mut aim, &split, 730.0, 300.0), Some(SplitPane::Right));
        assert_eq!(at(&mut aim, &split, 715.0, 300.0), Some(SplitPane::Left));
    }

    #[test]
    fn past_the_page_there_is_no_pane_and_the_row_stays_in_hand() {
        let (mut aim, a) = (SplitAim::default(), area());
        at(&mut aim, &a, 900.0, 300.0);
        // Out of the window, where letting go tears the tab off.
        assert_eq!(at(&mut aim, &a, 1300.0, 300.0), None);
        assert!(aim.is_out());
        assert_eq!(at(&mut aim, &a, 1100.0, 900.0), None);
        assert_eq!(at(&mut aim, &a, 1100.0, 300.0), Some(SplitPane::Right));
    }

    #[test]
    fn a_sidebar_on_the_right_or_across_the_top_leaves_the_same_way() {
        let right = DropArea {
            page: Rect::new(8.0, 36.0, 1000.0, 700.0),
            sidebar: Rect::new(1008.0, 0.0, 240.0, 800.0),
            rule: None,
        };
        let mut aim = SplitAim::default();
        assert_eq!(at(&mut aim, &right, 1000.0, 300.0), None);
        assert_eq!(at(&mut aim, &right, 980.0, 300.0), Some(SplitPane::Right));
        let top = DropArea {
            page: Rect::new(8.0, 82.0, 1000.0, 700.0),
            sidebar: Rect::new(0.0, 0.0, 1016.0, 82.0),
            rule: None,
        };
        let mut aim = SplitAim::default();
        assert_eq!(at(&mut aim, &top, 200.0, 100.0), None);
        assert_eq!(at(&mut aim, &top, 200.0, 110.0), Some(SplitPane::Left));
    }

    #[test]
    fn a_floating_sidebar_covers_the_page_under_it() {
        let floats = DropArea {
            page: Rect::new(0.0, 0.0, 1240.0, 800.0),
            sidebar: Rect::new(0.0, 0.0, 240.0, 800.0),
            rule: None,
        };
        let mut aim = SplitAim::default();
        assert_eq!(at(&mut aim, &floats, 100.0, 300.0), None);
        assert_eq!(at(&mut aim, &floats, 300.0, 300.0), Some(SplitPane::Left));
        // The left side is measured from the sidebar's edge, so it stays easy to hit.
        assert_eq!(at(&mut aim, &floats, 540.0, 300.0), Some(SplitPane::Left));
        assert_eq!(at(&mut aim, &floats, 100.0, 300.0), None);
    }

    fn drop(fresh: bool) -> SplitDrop {
        SplitDrop {
            pair: SplitPair::new(TabId::new(), TabId::new()),
            pane: SplitPane::Right,
            fresh,
        }
    }

    #[test]
    fn a_narrow_page_makes_no_room_unless_it_is_split_already() {
        assert!(drop(true).fits(2.0 * PANE_MIN + SPLIT_DIVIDER));
        assert!(!drop(true).fits(2.0 * PANE_MIN - 2.0));
        assert!(drop(false).fits(400.0));
        let d = drop(true);
        assert_eq!(d.tab(), d.pair.right());
        assert_eq!(d.kept(), d.pair.left());
    }

    #[test]
    fn a_slide_only_moves_the_pages() {
        let open = SplitLayout::new(1001.0, 600.0, 0.5);
        for side in [SplitPane::Left, SplitPane::Right] {
            let shut = SplitPhase::Shut.frames(open, side);
            let wide = SplitPhase::Wide.frames(open, side);
            for pane in [SplitPane::Left, SplitPane::Right] {
                assert_eq!(shut.frame(pane).width, wide.frame(pane).width);
                // The panes land exactly where the open split has them.
                assert_eq!(wide.frame(pane).x, open.frame(pane).x);
            }
            // Shut, the page has the whole sheet and the new pane none of it.
            assert_eq!(shut.frame(side.other()), Rect::new(0.0, 0.0, 1001.0, 600.0));
            let new = shut.frame(side);
            assert!(new.max_x() <= 0.0 || new.x >= 1001.0);
            assert_eq!(new.width, open.frame(side).width);
            assert_eq!(SplitPhase::Open.frames(open, side), open);
        }
    }
}
