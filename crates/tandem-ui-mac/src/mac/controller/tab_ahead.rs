//! Loading an unloaded tab again while the pointer rests on its row, behind
//! `TANDEM_TAB_AHEAD=1`.
//!
//! The model is [`crate::model::tab_ahead`]. This module runs its clock and
//! makes or drops the tab's page view. A tab loaded ahead is a hidden tab like
//! any other: the press mounts the view it already has.

use std::ptr::NonNull;
use std::time::Instant;

use block2::RcBlock;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};

use super::*;
use crate::model::UnloadReason;
use crate::model::tab_ahead::{FLAG, Step, TabAhead};

/// One window's tab ahead: the model and its timer.
pub(super) struct TabAheadRunner {
    on: bool,
    model: TabAhead,
    controller: Weak<ChromeController>,
    timer: Option<Retained<NSTimer>>,
}

impl TabAheadRunner {
    /// Off unless `TANDEM_TAB_AHEAD=1`. Reports to `controller`.
    pub(super) fn new(controller: &ChromeController) -> Self {
        let on = FLAG.is_on();
        if on {
            tracing::info!("loading unloaded tabs on hover is on");
        }
        Self {
            on,
            model: TabAhead::default(),
            controller: Weak::from(controller),
            timer: None,
        }
    }

    /// The tab loaded ahead and not yet opened, if any.
    pub(super) fn loaded(&self) -> Option<TabId> {
        self.model.loaded()
    }

    /// Runs the clock again in `after`, or stops it.
    fn schedule(&mut self, after: Option<std::time::Duration>) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        let Some(after) = after else { return };
        let weak = self.controller.clone();
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            if let Some(controller) = weak.load() {
                controller.with_state(State::tab_ahead_fired);
            }
        });
        // SAFETY: the timer is scheduled on the main run loop, the one this runs
        // on, so the block only ever runs on the main thread that made it.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                after.as_secs_f64().max(0.001),
                false,
                &block,
            )
        };
        // Common modes, so it runs while the pointer moves too.
        // SAFETY: a valid timer and the run loop's own constant.
        unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer = Some(timer);
    }
}

impl State {
    /// The pointer moved onto `hit` in the sidebar, or off it.
    pub(super) fn aim_tab_ahead(&mut self, hit: Option<SidebarHit>) {
        if !self.tab_ahead.on {
            return;
        }
        let tab = match hit {
            Some(SidebarHit::Item(item)) => item.tab(),
            _ => None,
        };
        // Agents' tabs and the private window's stay as they are.
        let tab = tab.filter(|t| {
            !self.kind().is_private() && self.browser.tab(*t).is_some_and(|t| t.agent.is_none())
        });
        let unloaded = tab.is_some_and(|t| {
            !self.tab_views.contains(t) && self.ui.mounted.as_ref().map(|m| m.0) != Some(t)
        });
        let now = Instant::now();
        self.tab_ahead.model.hover(tab, unloaded, now);
        self.run_tab_ahead(now);
    }

    /// `tab` came on screen or closed: it is an ordinary tab again.
    pub(super) fn tab_ahead_done(&mut self, tab: TabId) {
        if self.tab_ahead.on {
            self.tab_ahead.model.done_with(tab);
        }
    }

    fn tab_ahead_fired(&mut self) {
        self.run_tab_ahead(Instant::now());
    }

    fn run_tab_ahead(&mut self, now: Instant) {
        for step in self.tab_ahead.model.tick(now) {
            match step {
                Step::Load(tab) => self.load_tab_ahead(tab),
                Step::Unload(tab) => {
                    if self.unload_now(tab, UnloadReason::Idle) {
                        tracing::info!(%tab, "tab loaded ahead was not opened");
                    }
                }
            }
        }
        let next = self.tab_ahead.model.next_tick(Instant::now());
        self.tab_ahead.schedule(next);
    }

    /// Makes `tab`'s page view, off screen, so it loads again before the press.
    fn load_tab_ahead(&mut self, tab: TabId) {
        if self.tab_views.contains(tab) || !self.content.may_load_ahead() {
            self.tab_ahead.model.done_with(tab);
            return;
        }
        let Some(model) = self.browser.tab(tab).cloned() else {
            self.tab_ahead.model.done_with(tab);
            return;
        };
        let profile = self.browser.profile_of(tab);
        let mtm = self.mtm;
        let content = &mut self.content;
        let _view = self
            .tab_views
            .view_for(tab, || content.view_for_tab(&model, profile, mtm));
        self.note_view_profile(tab);
        self.idle.hidden(tab, Instant::now());
        tracing::info!(%tab, "unloaded tab loading ahead on hover");
    }
}
