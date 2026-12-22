//! Holding a dragged tab still over another row.
//!
//! Over a tab, the hold arms a folder: the row takes an ink outline and the
//! drop line hides, and letting go makes a folder of the two tabs and asks for
//! its name. Over a folded folder, the hold opens it so the tab can go inside.
//! The model is `model::layout::hold`. This module runs its clock.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};

use super::tab_drag::Drag;
use super::*;
use crate::model::layout::{HOLD_SECS, Hold, HoldTarget, SpaceLayout};

/// A hold and the timer that runs it out.
pub(super) struct Holding {
    pub(super) hold: Hold,
    controller: Weak<ChromeController>,
    timer: Option<Retained<NSTimer>>,
}

impl Holding {
    /// No hold yet, reporting to `controller` when one runs out.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            hold: Hold::default(),
            controller: Weak::from(controller),
            timer: None,
        }
    }

    fn start(&mut self, generation: u64) {
        self.stop();
        let weak = self.controller.clone();
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            if let Some(controller) = weak.load() {
                controller.with_state(|s| s.hold_fired(generation));
                controller.flush_requests();
            }
        });
        // SAFETY: the timer is scheduled on the main run loop, the one this runs
        // on, so the block only ever runs on the main thread that made it.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(HOLD_SECS, false, &block)
        };
        // Common modes, so the timer runs while the pointer is held down too.
        // SAFETY: a valid timer and the run loop's own constant.
        unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer = Some(timer);
    }

    fn stop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }
}

impl State {
    /// Aims the hold at the row under the pointer, as a drag moves.
    pub(super) fn aim_hold(&mut self, layout: &SpaceLayout, x: f64, y: f64, drag: &Drag) {
        let dragged_tab = drag
            .item
            .tab()
            .filter(|t| !self.browser.is_essential(*t))
            .filter(|t| self.browser.tab(*t).is_some_and(|t| t.agent.is_none()));
        let target = dragged_tab
            .and_then(|_| layout.hold_target(x, y, drag.item))
            .filter(|t| self.can_hold(*t));
        let was = self.hold.hold.armed();
        match self.hold.hold.aim(target) {
            Some(generation) => self.hold.start(generation),
            None if target.is_none() => self.hold.stop(),
            None => {}
        }
        if was != self.hold.hold.armed() {
            self.update_fills();
        }
        if self.hold.hold.armed().is_some() {
            self.ui.drop_line.setHidden(true);
        }
    }

    /// True when holding over `target` does something: a tab of yours, or a
    /// folded folder.
    fn can_hold(&self, target: HoldTarget) -> bool {
        match target {
            HoldTarget::Tab(t) => {
                !self.browser.is_essential(t)
                    && self.browser.tab(t).is_some_and(|t| t.agent.is_none())
            }
            HoldTarget::Folder(f) => self
                .browser
                .active_space()
                .folder(f)
                .is_some_and(|f| f.is_collapsed()),
        }
    }

    /// A hold's timer ran out.
    pub(super) fn hold_fired(&mut self, generation: u64) {
        self.hold.timer = None;
        match self.hold.hold.fire(generation) {
            Some(HoldTarget::Folder(folder)) => {
                self.browser.toggle_folder(folder);
                tracing::debug!(?folder, "folder opened by a hold");
                self.hold.hold.reset();
                self.render(ROWS_DURATION);
            }
            Some(HoldTarget::Tab(_)) => {
                self.ui.drop_line.setHidden(true);
                self.update_fills();
            }
            None => {}
        }
    }

    /// Ends any hold as a drag ends. Returns the tab an armed hold rested on.
    pub(super) fn end_hold(&mut self) -> Option<TabId> {
        let armed = self.hold.hold.armed();
        self.hold.hold.reset();
        self.hold.stop();
        match armed {
            Some(HoldTarget::Tab(t)) => Some(t),
            _ => None,
        }
    }

    /// True when `item` is the row an armed hold rests on.
    pub(super) fn is_held(&self, item: SidebarItem) -> bool {
        matches!(self.hold.hold.armed(), Some(HoldTarget::Tab(t)) if item == SidebarItem::Tab(t))
    }

    /// Makes a folder of the held tab and the dragged one, and asks for its name.
    pub(super) fn fold_held(&mut self, held: TabId, dragged: TabId) {
        match self.browser.new_folder_here(&[held, dragged], None) {
            Ok(Some(folder)) => {
                tracing::info!(?folder, "folder made by a hold");
                self.menu.rename = Some(folder);
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "no folder from the hold"),
        }
    }
}
