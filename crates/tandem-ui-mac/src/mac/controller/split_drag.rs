//! A tab held over the page: the split it would make shows before it is let go.
//!
//! The rules are `model::split_drop` and `model::browser::split_drop`. While the
//! tab is held, the sheet shows the drop's pair with both live pages, through
//! the same `split` views a real split uses, but the browser is not split. On a
//! whole page the panes slide in: only layers move, and the page that made room
//! lays out once, when the slide is over. Letting go makes the pair real, so
//! nothing on the sheet moves.

use super::glance::keys::{ESCAPE, KeyMonitor, monitor};
use super::*;
use crate::model::browser::Shown;
use crate::model::split::{DEFAULT_SPLIT_RATIO, SplitLayout, SplitPair};
use crate::model::split_drop::{DropArea, SplitAim, SplitDrop, SplitPhase};

/// How long the panes slide.
const SLIDE_DURATION: f64 = crate::tokens::motion::LAYOUT_MIN;

/// A drop shown on the sheet while its tab is held.
#[derive(Debug, Clone, Copy)]
struct Look {
    drop: SplitDrop,
    phase: SplitPhase,
    /// The tab went elsewhere, and the pane is sliding out.
    leaving: bool,
}

/// A tab held out of the list, and the split it looks at.
pub(super) struct SplitDrag {
    controller: Weak<ChromeController>,
    /// What showed before the row was pressed.
    shown: Option<Shown>,
    aim: SplitAim,
    look: Option<Look>,
    /// Counts slides, so one that was overtaken changes nothing when it ends.
    slide: u64,
    /// Hears Escape while a row is dragged.
    keys: Option<KeyMonitor>,
}

impl SplitDrag {
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            controller: Weak::from(controller),
            shown: None,
            aim: SplitAim::default(),
            look: None,
            slide: 0,
            keys: None,
        }
    }

    /// Forgets the press. A pane still sliding out goes on.
    fn reset(&mut self) {
        self.shown = None;
        self.aim = SplitAim::default();
        self.keys = None;
    }

    /// Where the pages of `pair`, then their outlines, sit now on a sheet that
    /// `open` lays out.
    pub(super) fn frames(&self, pair: SplitPair, open: SplitLayout) -> (SplitLayout, SplitLayout) {
        match self.look {
            Some(Look { drop, phase, .. }) if drop.pair == pair => (
                phase.frames(open, drop.pane),
                phase.outlines(open, drop.pane),
            ),
            _ => (open, open),
        }
    }
}

impl State {
    /// A row was pressed, and shows its tab next. Remembers what shows now, to
    /// split with if the press becomes a drag. A page of tandem's own, such as
    /// settings, is no tab to split with.
    pub(super) fn split_drag_pressed(&mut self) {
        self.split_drag.reset();
        if !self.cover_in_page() && self.fullscreen_tab().is_none() {
            self.split_drag.shown = self.browser.shown();
        }
    }

    /// The press became a drag. Escape ends it from here on.
    pub(super) fn split_drag_started(&mut self) {
        let controller = self.split_drag.controller.clone();
        self.split_drag.keys = monitor(move |_, press| {
            press.code == ESCAPE
                && controller
                    .load()
                    .and_then(|c| c.with_state(State::cancel_drag))
                    .unwrap_or(false)
        });
    }

    /// True while the dragged row is out of the list, over the page or past it.
    pub(super) fn row_is_out(&self) -> bool {
        self.split_drag.aim.is_out()
    }

    /// Where page coordinates start, in the window's.
    pub(super) fn page_origin_in_window(&self) -> (f64, f64) {
        let (ox, oy) = self.page_origin();
        let sidebar = self.chrome_now().sidebar;
        (sidebar.x + ox, sidebar.y + oy)
    }

    /// The held row moved to `x`, `y` in the window. Shows the split it would
    /// make there, or takes it away.
    pub(super) fn aim_split(&mut self, item: SidebarItem, x: f64, y: f64) {
        let Some(tab) = item.tab() else {
            return;
        };
        let chrome = self.chrome_now();
        let page = chrome.content;
        let split = (self.split_drag.shown.as_ref()).and_then(|s| self.browser.split_shown(s));
        let ratio = split.map_or(DEFAULT_SPLIT_RATIO, |p| p.ratio());
        let area = DropArea {
            page,
            sidebar: chrome.sidebar,
            rule: page.x + SplitLayout::new(page.width, page.height, ratio).divider.x,
        };
        self.split_drag.aim.follow(&area, x, y);
        let want = self.split_drag.aim.pane().and_then(|pane| {
            let shown = self.split_drag.shown.as_ref()?;
            let drop = self.browser.split_drop(tab, shown, pane)?;
            drop.fits(page.width).then_some(drop)
        });
        let have = self.split_drag.look.filter(|l| !l.leaving).map(|l| l.drop);
        match want {
            _ if want == have => {}
            Some(drop) => self.look_at_split(drop),
            None => self.leave_split(),
        }
    }

    /// Shows `drop` on the sheet, as if it were let go.
    fn look_at_split(&mut self, drop: SplitDrop) {
        let Some(shown) = self.split_drag.shown.clone() else {
            return;
        };
        let was = self.split_drag.look;
        self.browser.look_at_drop(&shown, &drop);
        // Pressing the row put the held tab on the sheet. It stays there as the
        // second page, so it never leaves the screen on its way to its pane.
        if self.ui.split.mate.is_none()
            && self.ui.mounted.as_ref().is_some_and(|m| m.0 == drop.tab())
        {
            self.ui.split.mate = self.ui.mounted.take();
        }
        let reduce = style::reduce_motion();
        let slides = drop.fresh && !reduce;
        let changes_side = was.is_some_and(|l| !l.leaving);
        self.split_drag.slide += 1;
        let look = |phase| {
            Some(Look {
                drop,
                phase,
                leaving: false,
            })
        };
        if slides && !changes_side {
            self.split_drag.look = look(SplitPhase::Shut);
            self.render(0.0);
            self.raise_mate();
            self.split_drag.look = look(SplitPhase::Wide);
            self.slide_split(Ease::Out);
        } else if slides {
            self.split_drag.look = look(SplitPhase::Open);
            self.slide_split(Ease::Out);
            // The outlines and the pill follow their tabs across.
            self.render(0.0);
        } else {
            self.split_drag.look = look(SplitPhase::Open);
            self.render(0.0);
            self.raise_mate();
            if let (true, false, Some((_, page))) = (reduce, changes_side, &self.ui.split.mate) {
                page.setAlphaValue(0.0);
                animate(FADE_DURATION, || page.setAlphaValue(1.0));
            }
        }
        // The keys stay with the page that stays, so going back leaves them there.
        self.content.focus_page(drop.kept());
        crate::mac::haptic::snap(&self.ui.window);
        tracing::debug!(tab = %drop.tab(), pane = ?drop.pane, "split looked at");
    }

    /// The held tab went elsewhere: the page goes back to how it was.
    fn leave_split(&mut self) {
        let Some(look) = self.split_drag.look.filter(|l| !l.leaving) else {
            return;
        };
        self.split_drag.slide += 1;
        if let Some(shown) = &self.split_drag.shown {
            self.browser.show_again(shown);
        }
        if !look.drop.fresh || style::reduce_motion() {
            self.split_drag.look = None;
            self.render(0.0);
            return;
        }
        let leave = |phase| {
            Some(Look {
                phase,
                leaving: true,
                ..look
            })
        };
        // The page takes its full width back first, so the slide uncovers it.
        self.split_drag.look = leave(SplitPhase::Wide);
        self.render(0.0);
        self.split_drag.look = leave(SplitPhase::Shut);
        self.slide_split(Ease::In);
    }

    /// Slides the panes to where the look has them now.
    fn slide_split(&self, ease: Ease) {
        let controller = self.split_drag.controller.clone();
        let slide = self.split_drag.slide;
        animate_then(
            SLIDE_DURATION,
            ease,
            || self.place_split(),
            move || {
                if let Some(controller) = controller.load() {
                    controller.with_state(|s| s.split_slid(slide));
                }
            },
        );
    }

    /// A slide ended. The page takes its pane's size, or the whole sheet again.
    fn split_slid(&mut self, slide: u64) {
        if slide != self.split_drag.slide {
            return;
        }
        let Some(look) = &mut self.split_drag.look else {
            return;
        };
        if look.leaving {
            self.split_drag.look = None;
            self.render(0.0);
        } else if look.phase != SplitPhase::Open {
            look.phase = SplitPhase::Open;
            self.place_split();
        }
    }

    /// The pair on the sheet: the one a held tab would make while it is looked
    /// at, else the active split.
    pub(super) fn sheet_split(&self) -> Option<SplitPair> {
        let active = self.browser.active_tab().map(|t| t.id);
        self.split_drag
            .look
            .map(|l| l.drop)
            .filter(|d| Some(d.kept()) == active && self.browser.tab(d.tab()).is_some())
            .map(|d| d.pair)
            .or_else(|| self.browser.active_split())
    }

    /// The tab was let go. Splits if it was over a pane, and focuses it. The
    /// caller renders. False if no split was showing.
    pub(super) fn drop_on_page(&mut self) -> bool {
        let look = self.split_drag.look.filter(|l| !l.leaving);
        let (Some(look), Some(shown)) = (look, self.split_drag.shown.clone()) else {
            return false;
        };
        if let Err(error) = self.browser.drop_split(&shown, &look.drop) {
            tracing::debug!(%error, "cannot split");
            self.leave_split();
            return false;
        }
        self.split_drag.look = None;
        self.split_drag.slide += 1;
        // A peeking sidebar has done its part.
        self.sidebar.set_peeking(false);
        tracing::info!(tab = %look.drop.tab(), pane = ?look.drop.pane, "tab dropped into a split");
        true
    }

    /// The drag is over, wherever it ended.
    pub(super) fn split_drag_ended(&mut self) {
        self.leave_split();
        self.split_drag.reset();
    }

    /// Escape during a drag: puts the row back, and shows what showed before the
    /// press. True if a drag was on.
    pub(super) fn cancel_drag(&mut self) -> bool {
        let Some(drag) = self.drag.filter(|d| d.active) else {
            return false;
        };
        self.drag = None;
        self.set_down(drag.item);
        self.end_hold();
        self.ui.drop_line.setHidden(true);
        self.leave_split();
        if let Some(shown) = &self.split_drag.shown {
            self.browser.show_again(shown);
        }
        self.split_drag.reset();
        self.render(ROWS_DURATION);
        tracing::debug!("drag cancelled");
        true
    }
}
