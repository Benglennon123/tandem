//! A two-finger swipe on the sidebar, which slides between spaces. Where it
//! settles, and how fast, is `model::swipe`.

use std::time::Instant;

use super::*;
use crate::model::swipe::Swipe;

/// How much a swipe past the first or last space moves, as a fraction of the finger travel.
const RUBBER_BAND: f64 = 0.25;

/// A swipe and the moment its clock started.
pub(super) struct Tracked {
    swipe: Swipe,
    since: Instant,
}

impl Tracked {
    fn start() -> Self {
        Self {
            swipe: Swipe::new(0.0),
            since: Instant::now(),
        }
    }

    fn now(&self) -> f64 {
        self.since.elapsed().as_secs_f64()
    }
}

impl State {
    pub(super) fn sidebar_swipe(&mut self, dx: f64, dy: f64, phase: ScrollPhase) -> bool {
        if self.on_top() && self.swipe.is_none() && self.scroll_strip(dx, dy) {
            return true;
        }
        match phase {
            ScrollPhase::Began => {
                self.swipe = Some(Tracked::start());
                true
            }
            ScrollPhase::Changed => {
                let Some(tracked) = &mut self.swipe else {
                    // A vertical gesture scrolls the tab list.
                    return self.scroll_list(dy);
                };
                if tracked.swipe.total() == 0.0 && dy.abs() > dx.abs() {
                    // Vertical scroll, not a space swipe.
                    self.swipe = None;
                    return self.scroll_list(dy);
                }
                let now = tracked.now();
                tracked.swipe.moved(dx, now);
                self.follow_swipe();
                true
            }
            ScrollPhase::Ended | ScrollPhase::Cancelled => {
                let Some(tracked) = self.swipe.take() else {
                    return false;
                };
                let (swipe, now) = (tracked.swipe, tracked.now());
                let width = self.sidebar.width();
                let before = self.browser.active_space_index();
                if phase == ScrollPhase::Ended
                    && let Some(next) = swipe.step(width, now)
                {
                    self.browser.cycle_space(next);
                    crate::mac::usage::feature_via(
                        tandem_telemetry::Feature::SpaceSwitched,
                        tandem_telemetry::Via::Swipe,
                    );
                }
                let switched = self.browser.active_space_index() != before;
                self.render(swipe.settle_secs(switched, width, now));
                true
            }
            // Momentum and mouse wheels scroll the list when they run up or down.
            ScrollPhase::Other => dy.abs() > dx.abs() && self.scroll_list(dy),
        }
    }

    /// Puts the spaces under the fingers. Only their frames move, so this skips
    /// the full render: it runs on every scroll event, up to 120 times a second.
    fn follow_swipe(&self) {
        let ui = &self.ui;
        if self.on_top() {
            self.apply_sidebar_frames(&self.chrome_now());
            return;
        }
        let (width, height) = self.sidebar_size();
        let foot = self.foot_for(width, height);
        let active = self.browser.active_space_index();
        let offset = self.swipe_offset();
        for (index, space) in self.browser.spaces().iter().enumerate() {
            if let Some(page) = ui.pages.get(&space.id()) {
                page.view.setFrame(ns_rect(layout::page_frame(
                    index, active, width, foot.top, offset,
                )));
            }
        }
        // The list's scroll bar and hairline hide while spaces slide.
        if offset != 0.0 {
            ui.list_scroller.setHidden(true);
            ui.list_edge.setHidden(true);
        }
    }

    /// The swipe offset to draw, with resistance past the first and last space.
    pub(super) fn swipe_offset(&self) -> f64 {
        let Some(tracked) = &self.swipe else {
            return 0.0;
        };
        let total = tracked.swipe.total();
        let index = self.browser.active_space_index();
        let last = self.browser.spaces().len() - 1;
        if (index == 0 && total > 0.0) || (index == last && total < 0.0) {
            total * RUBBER_BAND
        } else {
            total
        }
    }
}
