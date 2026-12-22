//! Idle tab unloading: tabs off screen too long give their page back.
//!
//! [`crate::model::unload`] picks the tabs. This drops their page views and tells
//! the content source, which closes the browser. The tab keeps its title, favicon
//! and URL in the sidebar. Selecting it asks the source for a new view, which loads
//! the URL again.
//!
//! Under memory pressure, [`State::unload_largest_tabs`] unloads the hidden tabs
//! whose pages hold the most memory first. With `TANDEM_ONE_LIVE_PAGE`, quiet
//! hidden tabs unload soon, see [`crate::model::IdleTabs::due_soon`].
//!
//! The tabs on screen unload once nobody has seen the window for
//! [`crate::model::unload::AWAY_AFTER`]. Such a tab stays active and its old view stays
//! mounted, showing its last frame, but it holds no page. [`State::back_in_sight`]
//! mounts it anew when the window can be seen again.

use std::collections::HashMap;

use objc2_app_kit::NSWindowOcclusionState;

use crate::model::{FrontStep, UnloadPolicy, UnloadReason, Unloaded, shares};

use super::*;

impl State {
    /// Sets when idle tabs unload, and unloads any already due.
    pub(crate) fn set_unload_policy(&mut self, policy: UnloadPolicy) {
        tracing::info!(after = ?policy.after, away = ?policy.away, "idle tab unloading");
        self.idle.set_policy(policy);
        self.unload_off_screen();
    }

    /// Unloads every tab past the policy's time: off screen, or with the human
    /// away. `app_active` says whether tandem is the active app. Returns how many
    /// unloaded.
    pub(crate) fn unload_idle_tabs(&mut self, app_active: bool) -> Unloaded {
        self.idle
            .look(app_active, self.window_visible(), Instant::now());
        Unloaded {
            idle: self.unload_off_screen(),
            away: self.unload_away(),
        }
    }

    /// True when any part of the window can be seen. macOS says no when it is
    /// covered, minimized, hidden or on another desktop, or the display sleeps.
    pub(super) fn window_visible(&self) -> bool {
        self.ui
            .window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible)
    }

    /// Unloads the tab left last and the tabs on screen once the human has been
    /// away past the policy's time. Returns how many unloaded.
    fn unload_away(&mut self) -> usize {
        let now = Instant::now();
        let views = &self.tab_views;
        let (content, pip) = (&self.content, &self.pip);
        let fullscreen = self.fullscreen_tab();
        let live = |id| {
            pip.in_call(id)
                || pip.floating() == Some(id)
                || fullscreen == Some(id)
                || content.holds_work(id)
        };
        let hidden = self
            .idle
            .due_away(&self.browser, |id| views.contains(id), live, now);
        let front: Vec<TabId> = [self.ui.mounted.as_ref(), self.ui.split.mate.as_ref()]
            .into_iter()
            .flatten()
            .map(|m| m.0)
            .filter(|id| views.contains(*id))
            .collect();
        let steps = self.idle.front_away(&self.browser, &front, live, now);
        let mut unloaded = self.unload(hidden, UnloadReason::Away, |tab| {
            tracing::info!(%tab, "tab left last unloaded while away");
        });
        for step in steps {
            match step {
                FrontStep::Ask(tab) => self.content.ask_before_unload(tab),
                FrontStep::Unload(tab) => {
                    self.let_go(tab, UnloadReason::Away);
                    unloaded += 1;
                    tracing::info!(%tab, "front tab unloaded while away");
                }
            }
        }
        unloaded
    }

    /// True for the tab mounted in front and a split's other half.
    pub(super) fn is_on_screen(&self, tab: TabId) -> bool {
        self.ui.mounted.as_ref().is_some_and(|m| m.0 == tab) || self.is_split_mate(tab)
    }

    /// macOS says the window came into sight or left it.
    pub(super) fn sight_changed(&mut self) {
        let visible = self.window_visible();
        tracing::debug!(visible, "window sight changed");
        if visible {
            self.back_in_sight();
        }
    }

    /// The window can be seen again, or an agent wants one of its tabs. Tabs on
    /// screen that unloaded while the human was away load again behind their last
    /// frame.
    pub(crate) fn back_in_sight(&mut self) {
        self.idle.seen();
        let views = &self.tab_views;
        let rests = |m: &(TabId, _)| !views.contains(m.0);
        let old = self.ui.mounted.take_if(|m| rests(m));
        let mate = self.ui.split.mate.as_ref().is_some_and(rests);
        if old.is_none() && !mate {
            return;
        }
        if mate {
            self.unmount_mate();
        }
        self.render(0.0);
        // Only now, so the old frame shows until the new view covers it.
        if let Some((tab, view)) = old {
            view.removeFromSuperview();
            tracing::info!(%tab, "back to a tab unloaded while away");
        }
    }

    /// Unloads tabs off screen past the policy's times. Returns how many.
    fn unload_off_screen(&mut self) -> usize {
        let views = &self.tab_views;
        let now = Instant::now();
        let due = self.idle.due(&self.browser, |id| views.contains(id), now);
        let (content, pip) = (&self.content, &self.pip);
        let mut soon = self.idle.due_soon(
            &self.browser,
            |id| views.contains(id),
            |id| pip.in_call(id) || content.must_stay_live(id),
            now,
        );
        soon.retain(|id| !due.contains(id));
        let unloaded = self.unload(due, UnloadReason::Idle, |tab| {
            tracing::info!(%tab, "idle tab unloaded");
        });
        unloaded
            + self.unload(soon, UnloadReason::Idle, |tab| {
                tracing::info!(%tab, "quiet tab unloaded soon");
            })
    }

    /// Under memory pressure: unloads up to `count` hidden tabs, those whose pages
    /// hold the most memory first. `sizes` is each process's footprint in bytes, by
    /// process ID. Returns how many unloaded.
    pub(crate) fn unload_largest_tabs(&mut self, sizes: &HashMap<i32, u64>, count: usize) -> usize {
        let renderers: HashMap<_, _> = self
            .browser
            .tabs()
            .filter(|t| self.tab_views.contains(t.id))
            .filter_map(|t| Some((t.id, self.content.tab_renderer(t.id)?)))
            .collect();
        let bytes = shares(&renderers, sizes);
        let views = &self.tab_views;
        let picked = self.idle.largest(
            &self.browser,
            |id| views.contains(id),
            &bytes,
            Instant::now(),
            count,
        );
        self.unload(picked, UnloadReason::Pressure, |tab| {
            let mb = bytes.get(&tab).map_or(0, |b| b >> 20);
            tracing::info!(target: "tandem::perf", what = "memory pressure", %tab, mb, "tab unloaded under memory pressure");
        })
    }

    /// Unloads `tab` now for `reason`, as if it were due. False if it cannot
    /// unload, such as the tab on screen. The instant benchmark uses it.
    pub(super) fn unload_now(&mut self, tab: TabId, reason: UnloadReason) -> bool {
        let loaded = self.tab_views.contains(tab);
        loaded
            && self.unload(
                vec![tab],
                reason,
                |tab| tracing::info!(%tab, "tab unloaded now"),
            ) == 1
    }

    /// Unloads `tabs` for `reason`, except the one mounted, a split's other half and
    /// a tab in picture in picture. Calls `log` for each. Returns how many unloaded.
    fn unload(&mut self, tabs: Vec<TabId>, reason: UnloadReason, log: impl Fn(TabId)) -> usize {
        let mut unloaded = 0;
        for tab in tabs {
            if self.is_on_screen(tab) || self.pip_tab() == Some(tab) {
                continue;
            }
            self.let_go(tab, reason);
            unloaded += 1;
            log(tab);
        }
        if unloaded > 0 {
            self.check_pages();
        }
        unloaded
    }

    /// Drops the tab's page view and tells the content source why.
    fn let_go(&mut self, tab: TabId, reason: UnloadReason) {
        self.tab_views.release(tab);
        self.idle.forget(tab);
        self.row_spinners.rested(tab);
        self.content.tab_unloaded(tab, reason);
    }
}
