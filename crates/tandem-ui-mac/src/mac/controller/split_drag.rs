//! A tab held over the page: a pane opens for it before it is let go.
//!
//! The rules are `model::split_drop` and `model::browser::split_drop`, the views
//! `split_card`. Out of the list the tab is a small card under the pointer, and
//! the page from before the press shows again. Near a side of that page the page
//! slides over and an empty pane opens there. Only layers move, and the page lays
//! out once, when the slide is over. On a page already split the empty pane
//! covers the pane the tab would take. Letting go makes the split.

use super::glance::keys::{ESCAPE, KeyMonitor, monitor};
use super::split_card::{SplitCard, SplitRoom};
use super::*;
use crate::model::browser::Shown;
use crate::model::split::SplitLayout;
use crate::model::split_drop::{DropArea, SplitAim, SplitDrop, SplitPhase};

/// How long the page slides, and the empty pane fades.
const SLIDE_DURATION: f64 = crate::tokens::motion::FAST;

/// A drop the page has opened a pane for while its tab is held.
#[derive(Debug, Clone, Copy)]
struct Look {
    drop: SplitDrop,
    phase: SplitPhase,
    /// The tab went elsewhere, and the pane is closing.
    leaving: bool,
}

/// The views of a drag, built the first time a tab leaves the list.
struct DragViews {
    card: SplitCard,
    room: SplitRoom,
}

/// A tab held out of the list, and the pane open for it.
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
    views: Option<DragViews>,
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
            views: None,
        }
    }

    /// Forgets the press. A pane still closing goes on.
    fn reset(&mut self) {
        self.shown = None;
        self.aim = SplitAim::default();
        self.keys = None;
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

    /// The held row moved to `x`, `y` in the window. Opens a pane where it would
    /// land, or closes it.
    pub(super) fn aim_split(&mut self, item: SidebarItem, x: f64, y: f64) {
        let Some(tab) = item.tab() else {
            return;
        };
        let chrome = self.chrome_now();
        let page = chrome.content;
        let split = (self.split_drag.shown.as_ref()).and_then(|s| self.browser.split_shown(s));
        let area = DropArea {
            page,
            sidebar: chrome.sidebar,
            rule: split.map(|p| page.x + SplitLayout::new(page.width, 0.0, p.ratio()).divider.x),
        };
        let was_out = self.row_is_out();
        self.split_drag.aim.follow(&area, x, y);
        if self.row_is_out() != was_out {
            self.carry(item, !was_out);
        }
        if let (true, Some(views)) = (self.row_is_out(), &self.split_drag.views) {
            views.card.follow(x, y);
        }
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

    /// The held row or tile left the list, or came back to it. Out of the list
    /// a card stands in for it, and the page from before the press shows.
    fn carry(&mut self, item: SidebarItem, out: bool) {
        self.hide_held(item, out);
        if !out {
            if let Some(views) = &self.split_drag.views {
                views.card.hide();
            }
            return;
        }
        self.end_hold();
        if self.split_drag.views.is_none() {
            self.split_drag.views = Some(DragViews {
                card: SplitCard::new(self.mtm, &self.ui.root),
                room: SplitRoom::new(self.mtm, self.kind().is_private()),
            });
        }
        let tab = item.tab().and_then(|t| self.browser.tab(t));
        if let (Some(views), Some(tab)) = (&self.split_drag.views, tab) {
            views.card.show(tab, self.held_icon(item).as_deref());
        }
        self.show_page_from_before();
    }

    /// Shows the page from before the press again, with the keys.
    fn show_page_from_before(&mut self) {
        let Some(shown) = &self.split_drag.shown else {
            return;
        };
        if self.browser.show_again(shown) {
            self.render(0.0);
            if let Some(active) = self.browser.active_tab().map(|t| t.id) {
                self.content.focus_page(active);
            }
        }
    }

    /// Opens an empty pane where `drop` would put the tab.
    fn look_at_split(&mut self, drop: SplitDrop) {
        let was = self.split_drag.look;
        self.split_drag.slide += 1;
        let slides = drop.fresh && !style::reduce_motion();
        let look = |phase| {
            Some(Look {
                drop,
                phase,
                leaving: false,
            })
        };
        // A pane still closing opens again from where it is.
        let closing = was.is_some_and(|l| l.drop.pane == drop.pane);
        if slides && !closing {
            self.split_drag.look = look(SplitPhase::Shut);
            self.place_look();
        }
        let opens = if slides {
            SplitPhase::Wide
        } else {
            SplitPhase::Open
        };
        self.split_drag.look = look(opens);
        if slides {
            self.raise_room(1.0);
        } else {
            self.place_look();
            self.raise_room(0.0);
        }
        self.slide_split(Ease::Out, 1.0);
        crate::mac::haptic::snap(&self.ui.window);
        tracing::debug!(tab = %drop.tab(), pane = ?drop.pane, "pane opened for a held tab");
    }

    /// The held tab went elsewhere: the pane closes and the page is as it was.
    fn leave_split(&mut self) {
        let Some(look) = self.split_drag.look.filter(|l| !l.leaving) else {
            return;
        };
        self.split_drag.slide += 1;
        let leave = |phase| {
            Some(Look {
                phase,
                leaving: true,
                ..look
            })
        };
        if !look.drop.fresh || style::reduce_motion() {
            self.split_drag.look = leave(look.phase);
            self.slide_split(Ease::In, 0.0);
            return;
        }
        // The page takes its full width back first, so the slide uncovers it.
        self.split_drag.look = leave(SplitPhase::Wide);
        self.place_look();
        self.split_drag.look = leave(SplitPhase::Shut);
        self.slide_split(Ease::In, 1.0);
    }

    /// Slides the page and the empty pane to where the look has them now, with
    /// the pane fading to `alpha`.
    fn slide_split(&self, ease: Ease, alpha: f64) {
        let controller = self.split_drag.controller.clone();
        let slide = self.split_drag.slide;
        animate_then(
            SLIDE_DURATION,
            ease,
            || {
                self.place_look();
                if let Some(views) = &self.split_drag.views {
                    views.room.fade(alpha);
                }
            },
            move || {
                if let Some(controller) = controller.load() {
                    controller.with_state(|s| s.split_slid(slide));
                }
            },
        );
    }

    /// A slide ended. The page takes the size it will have, or the whole sheet.
    fn split_slid(&mut self, slide: u64) {
        if slide != self.split_drag.slide {
            return;
        }
        let Some(look) = &mut self.split_drag.look else {
            return;
        };
        if look.leaving {
            self.end_look();
        } else if look.phase != SplitPhase::Open {
            look.phase = SplitPhase::Open;
            self.place_look();
        }
    }

    /// Sets the frames of the empty pane and of the page that makes room for it.
    fn place_look(&self) {
        let (Some(look), Some(views)) = (self.split_drag.look, &self.split_drag.views) else {
            return;
        };
        let Look { drop, phase, .. } = look;
        let size = self.ui.clip.bounds().size;
        let open = SplitLayout::new(size.width, size.height, drop.pair.ratio());
        let layout = if drop.fresh {
            phase.frames(open, drop.pane)
        } else {
            open
        };
        views.room.place(layout.frame(drop.pane), drop.pane);
        if let (true, Some((_, page))) = (drop.fresh, &self.ui.mounted) {
            page.setFrame(ns_rect(layout.frame(drop.pane.other())));
        }
    }

    /// Puts the empty pane over the pages, at `alpha`.
    fn raise_room(&self, alpha: f64) {
        if let Some(views) = &self.split_drag.views {
            views.room.raise(&self.ui.clip, alpha);
        }
    }

    /// Takes the empty pane away and gives the page the whole sheet back.
    fn end_look(&mut self) {
        self.split_drag.slide += 1;
        let Some(look) = self.split_drag.look.take() else {
            return;
        };
        if let Some(views) = &self.split_drag.views {
            views.room.remove();
        }
        if let (true, Some((_, page))) = (look.drop.fresh, &self.ui.mounted) {
            page.setFrame(self.ui.clip.bounds());
        }
    }

    /// Keeps the open pane right after a render. If another page came up under
    /// it, such as when its tab closed, the pane goes away.
    pub(super) fn sync_split_drag(&mut self) {
        let Some(look) = self.split_drag.look else {
            return;
        };
        let kept = look.drop.kept();
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        if mounted != Some(kept) && !self.is_split_mate(kept) {
            self.end_look();
        }
    }

    /// The tab was let go. Splits if a pane was open for it, and focuses it. The
    /// caller renders. False if none was.
    pub(super) fn drop_on_page(&mut self) -> bool {
        let look = self.split_drag.look.filter(|l| !l.leaving);
        let (Some(Look { drop, .. }), Some(shown)) = (look, self.split_drag.shown.clone()) else {
            return false;
        };
        if let Err(error) = self.browser.drop_split(&shown, &drop) {
            tracing::debug!(%error, "cannot split");
            self.leave_split();
            return false;
        }
        self.split_drag.look = None;
        self.split_drag.slide += 1;
        if let Some(views) = &self.split_drag.views {
            views.room.remove();
        }
        // The page that stays goes on beside the new one without leaving the sheet.
        let stays = self.ui.mounted.as_ref().is_some_and(|m| m.0 == drop.kept());
        if stays && !self.is_split_mate(drop.tab()) {
            self.unmount_mate();
            self.ui.split.mate = self.ui.mounted.take();
        }
        // A peeking sidebar has done its part.
        self.sidebar.set_peeking(false);
        tracing::info!(tab = %drop.tab(), pane = ?drop.pane, "tab dropped into a split");
        true
    }

    /// The drag is over, wherever it ended.
    pub(super) fn split_drag_ended(&mut self) {
        self.leave_split();
        if let Some(views) = &self.split_drag.views {
            views.card.hide();
        }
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
        self.show_page_from_before();
        self.split_drag_ended();
        self.render(ROWS_DURATION);
        tracing::debug!("drag cancelled");
        true
    }
}
