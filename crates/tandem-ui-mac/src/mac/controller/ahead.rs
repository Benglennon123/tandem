//! Loading ahead from the command bar, behind `TANDEM_LOAD_AHEAD=1`.
//!
//! The model is [`crate::model::ahead`]. This module runs its clock on a timer,
//! warms connections through the content source, and holds the one hidden page
//! loading ahead. That page is a real page with its own [`TabId`], in no space,
//! like a quick window's. Return moves it into the new tab with its live view,
//! so it never loads again. Anything else drops it.
//!
//! It also times every page Return opens from the bar, from the key press to
//! its page committing and loading, as `what=command open` under `tandem::perf`.

use std::ptr::NonNull;
use std::time::{Duration, Instant, SystemTime};

use block2::RcBlock;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};
use tandem_core::SessionId;

use super::*;
use crate::model::Tab;
use crate::model::ahead::{Ahead, AheadMode, FLAG, Step};
use crate::model::side_page::{self, PageReport};

/// The page loading ahead, until Return or a drop.
struct AheadPage {
    tab: Tab,
    /// The profile it loads in: the active space's when it started.
    profile: Option<SessionId>,
    /// Its page committed.
    committed: bool,
    /// Its page finished loading.
    loaded: bool,
}

/// A page Return opened, timed until it commits and loads.
struct Opened {
    tab: TabId,
    at: Instant,
    /// It came from a page loaded ahead.
    ahead: bool,
    commit: Option<Duration>,
}

/// One window's loading ahead: the model, its timer and the hidden page.
pub(super) struct AheadRunner {
    mode: AheadMode,
    ahead: Ahead,
    page: Option<AheadPage>,
    opened: Option<Opened>,
    controller: Weak<ChromeController>,
    timer: Option<Retained<NSTimer>>,
    /// The predictor's model, when `TANDEM_PREDICT_AHEAD` is on. See `predict.rs`.
    predict: Option<Arc<crate::model::predict::Live>>,
}

impl AheadRunner {
    /// On unless `TANDEM_LOAD_AHEAD` turns it off or down. Reports to `controller`.
    pub(super) fn new(controller: &ChromeController) -> Self {
        let mode = AheadMode::from_flag(std::env::var(FLAG).ok().as_deref());
        if mode != AheadMode::Off {
            tracing::info!(?mode, "loading ahead from the command bar is on");
        }
        Self {
            mode,
            ahead: Ahead::default(),
            page: None,
            opened: None,
            controller: Weak::from(controller),
            timer: None,
            predict: None,
        }
    }

    /// Lets the predictor decide which top matches load ahead.
    pub(super) fn set_predict(&mut self, live: Option<Arc<crate::model::predict::Live>>) {
        self.predict = live;
    }

    /// The predictor's model, if it decides.
    pub(super) fn predict(&self) -> Option<&Arc<crate::model::predict::Live>> {
        self.predict.as_ref()
    }

    /// The hidden page's tab, if one is loading ahead.
    pub(super) fn tab(&self) -> Option<TabId> {
        self.page.as_ref().map(|p| p.tab.id)
    }

    /// Runs the clock again in `after`, or stops it.
    fn schedule(&mut self, after: Option<Duration>) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        let Some(after) = after else { return };
        let weak = self.controller.clone();
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            if let Some(controller) = weak.load() {
                controller.with_state(State::ahead_fired);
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
        // Common modes, so it runs while a key is held down too.
        // SAFETY: a valid timer and the run loop's own constant.
        unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer = Some(timer);
    }
}

impl State {
    /// The command bar's rows changed. Aims at its top match and runs what is due.
    pub(super) fn follow_ahead(&mut self) {
        if self.ahead.mode == AheadMode::Off {
            return;
        }
        let agent_tab = match self.command.mode() {
            Some(CommandMode::EditUrl(tab)) => {
                self.browser.tab(tab).is_none_or(|t| t.agent.is_some())
            }
            _ => false,
        };
        let private = self.kind().is_private();
        let predict = |typed: &str, url: &str| self.predict_confidence(Some(typed), url);
        let predict: Option<&crate::model::ahead::Predict<'_>> =
            self.ahead.predict().is_some().then_some(&predict);
        let target = self
            .command
            .ahead_target(private, agent_tab, SystemTime::now(), predict);
        let target = self.ahead.mode.limit(target);
        if self.ahead.ahead.aims_at(target.as_ref()) {
            return;
        }
        let now = Instant::now();
        let steps = self.ahead.ahead.aim(target, now);
        self.run_ahead(steps, now);
    }

    /// The clock ran out: run what is due.
    fn ahead_fired(&mut self) {
        let now = Instant::now();
        let steps = self.ahead.ahead.tick(now);
        self.run_ahead(steps, now);
    }

    /// The command bar closed. The page loading ahead, if any, goes.
    pub(super) fn ahead_closed(&mut self) {
        if let Some(tab) = self.ahead.ahead.close() {
            self.drop_ahead(tab);
        }
        self.ahead.schedule(None);
    }

    fn run_ahead(&mut self, steps: Vec<Step>, now: Instant) {
        let mut steps = steps;
        steps.extend(self.ahead.ahead.tick(now));
        for step in steps {
            match step {
                Step::Warm { origin, connect } => {
                    let profile = self.browser.active_space().profile();
                    tracing::debug!(%origin, connect, "warming the top match");
                    self.content.warm(&origin, connect, profile);
                }
                Step::Load(url) => self.load_ahead(url, now),
                Step::Drop(tab) => self.drop_ahead(tab),
            }
        }
        let next = self.ahead.ahead.next_tick(Instant::now());
        self.ahead.schedule(next);
    }

    /// Starts loading `url` in a hidden page, muted, in the active space's profile,
    /// unless memory or power is short.
    fn load_ahead(&mut self, url: String, now: Instant) {
        if !self.content.may_load_ahead() {
            tracing::debug!("not loading ahead: memory or power is short");
            return;
        }
        let profile = self.browser.active_space().profile();
        let mut tab = Tab::new(url.clone(), "");
        tab.nav.loading = true;
        let id = tab.id;
        let view = self.content.view_ahead(&tab, profile, self.mtm);
        // Nothing of a page loaded ahead may be heard before it is opened.
        self.content.set_muted(id, true);
        self.tab_views.hold_ahead(id, view);
        self.ahead.page = Some(AheadPage {
            tab,
            profile,
            committed: false,
            loaded: false,
        });
        self.ahead.ahead.started(id, url, now);
        tracing::info!(tab = %id, "loading the top match ahead");
    }

    /// Drops the hidden page in `tab`.
    fn drop_ahead(&mut self, tab: TabId) {
        if self.ahead.page.as_ref().is_some_and(|p| p.tab.id == tab) {
            self.ahead.page = None;
        }
        if let Some(view) = self.tab_views.release_ahead(tab) {
            view.removeFromSuperview();
        }
        self.content.tab_closed(tab);
        tracing::info!(%tab, "page loaded ahead dropped");
    }

    /// Return opens `url` in a new tab: the live page loaded ahead when it is
    /// that page, or a new one.
    pub(super) fn open_from_command(&mut self, url: String) {
        self.browser.record_typed(url.clone());
        let at = Instant::now();
        let taken = self.ahead.ahead.take(&url);
        let page = taken.and_then(|tab| {
            let page = self.ahead.page.take_if(|p| p.tab.id == tab);
            if page.is_none() {
                self.drop_ahead(tab);
            }
            page
        });
        let Some(page) = page else {
            let tab = self.browser.open_tab(url, "");
            self.time_opened(tab, at, false, false, false);
            return;
        };
        let tab = page.tab.id;
        self.tab_views.promote_ahead(tab);
        // If the space changed profile since, the page loads again.
        self.view_profiles.insert(tab, page.profile);
        let mut model = page.tab;
        model.nav.loading = !page.loaded;
        self.browser.attach(model);
        self.content.ahead_opened(tab);
        self.content.set_muted(tab, false);
        if page.committed {
            self.history_url_committed(tab);
            self.history_title_changed(tab);
        }
        tracing::info!(%tab, committed = page.committed, loaded = page.loaded, "page loaded ahead opened");
        self.time_opened(tab, at, true, page.committed, page.loaded);
    }

    /// The page loading ahead in `tab` asked for a dialog, popup or the like. It
    /// goes, and does not load ahead again while the bar stays open.
    pub(crate) fn ahead_refused(&mut self, tab: TabId) {
        if self.ahead.ahead.refuse(tab) {
            self.drop_ahead(tab);
        }
    }

    /// True when `tab` is the page loading ahead.
    pub(crate) fn holds_ahead(&self, tab: TabId) -> bool {
        self.ahead.tab() == Some(tab)
    }

    /// Takes a page report for the page loading ahead. Returns false if `tab` is
    /// not it.
    pub(super) fn ahead_report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        let Some(page) = self.ahead.page.as_mut().filter(|p| p.tab.id == tab) else {
            return false;
        };
        match &report {
            PageReport::Url(_) => page.committed = true,
            PageReport::Nav(nav) if page.committed && !nav.loading => page.loaded = true,
            _ => {}
        }
        side_page::apply(&mut page.tab, report);
        true
    }

    /// Starts timing a page Return opened. One already committed or loaded
    /// counts as at once.
    fn time_opened(&mut self, tab: TabId, at: Instant, ahead: bool, committed: bool, loaded: bool) {
        self.ahead.opened = Some(Opened {
            tab,
            at,
            ahead,
            commit: committed.then_some(Duration::ZERO),
        });
        if loaded {
            self.opened_loaded(tab);
        }
    }

    /// A sidebar tab's page committed. Times it if Return just opened it.
    pub(super) fn opened_committed(&mut self, tab: TabId) {
        if let Some(o) = self.ahead.opened.as_mut().filter(|o| o.tab == tab)
            && o.commit.is_none()
        {
            o.commit = Some(o.at.elapsed());
        }
    }

    /// A sidebar tab's page loading state changed. Logs the time if Return just
    /// opened it and it has loaded.
    pub(super) fn opened_nav(&mut self, tab: TabId, nav: NavState) {
        let committed = self
            .ahead
            .opened
            .as_ref()
            .is_some_and(|o| o.tab == tab && o.commit.is_some());
        if committed && !nav.loading {
            self.opened_loaded(tab);
        }
    }

    fn opened_loaded(&mut self, tab: TabId) {
        let Some(o) = self.ahead.opened.take_if(|o| o.tab == tab) else {
            return;
        };
        let us = |d: Duration| u64::try_from(d.as_micros()).unwrap_or(u64::MAX);
        tracing::debug!(
            target: "tandem::perf",
            what = "command open",
            %tab,
            ahead = o.ahead,
            commit_us = o.commit.map(us),
            loaded_us = us(o.at.elapsed()),
            "timed"
        );
    }
}
