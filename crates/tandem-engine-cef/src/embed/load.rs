//! Load handler: loading state and history, and how long each load takes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use super::*;
use crate::history_step::Steps;
use crate::load_timing::LoadClock;

thread_local! {
    /// Each browser's load clock, by browser ID. UI thread only.
    static CLOCKS: RefCell<HashMap<i32, LoadClock>> = RefCell::new(HashMap::new());
    /// Each browser's back or forward step in progress, by browser ID. UI thread only.
    static STEPS: RefCell<HashMap<i32, Steps>> = RefCell::new(HashMap::new());
}

fn steps<R>(id: i32, f: impl FnOnce(&mut Steps) -> R) -> R {
    STEPS.with(|s| f(s.borrow_mut().entry(id).or_default()))
}

/// The app asked the browser to go back or forward.
pub(super) fn step_asked(id: i32) {
    steps(id, |s| s.asked(Instant::now()));
}

/// A main frame request went out with `transition`. See [`crate::history_step`].
pub(super) fn main_frame_requested(id: i32, transition: u32) {
    steps(id, |s| s.requested(transition, Instant::now()));
}

/// Reports a finished back or forward step.
fn step_done(events: &PageEvents, step: Option<crate::history_step::HistoryStep>) {
    let Some(step) = step else {
        return;
    };
    let ms = |d: std::time::Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
    tracing::debug!(
        target: "tandem::perf",
        what = "history step",
        cached = step.cached,
        commit_ms = ms(step.commit),
        done_ms = ms(step.done),
        "back or forward"
    );
    events(PageEvent::HistoryStep(step));
}

fn clock<R>(id: i32, f: impl FnOnce(&mut LoadClock) -> R) -> R {
    CLOCKS.with(|c| f(c.borrow_mut().entry(id).or_default()))
}

/// Forgets a closed browser's load clock.
pub(super) fn forget(id: i32) {
    CLOCKS.with(|c| c.borrow_mut().remove(&id));
    STEPS.with(|s| s.borrow_mut().remove(&id));
}

/// Logs a finished load under `tandem::perf` as `what=page load`.
fn ended(id: i32) {
    let Some(time) = clock(id, |c| c.ended(Instant::now())) else {
        return;
    };
    let us = |d: std::time::Duration| u64::try_from(d.as_micros()).unwrap_or(u64::MAX);
    let commit_us = time.commit.map(us);
    tracing::debug!(
        target: "tandem::perf",
        what = "page load",
        browser = id,
        commit_us,
        elapsed_us = us(time.done),
        "timed"
    );
}

wrap_load_handler! {
    pub(super) struct EmbedLoadHandler {
        events: PageEvents,
        favicon: FaviconRequest,
        audible: PageAudio,
        private: bool,
    }

    impl LoadHandler {
        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: i32,
        ) {
            if let Some(frame) = frame.as_deref() {
                process_sites::ask(frame);
            }
            let Some(frame) = frame.filter(|f| f.is_main() != 0) else {
                return;
            };
            let Some(browser) = browser else {
                return;
            };
            // CEF often reports no icon URLs, even for pages that declare them.
            // Then read the icon links from the page source, ending with the
            // site's /favicon.ico, as other browsers do.
            let reported = !self.favicon.lock().unwrap_or_else(PoisonError::into_inner).is_empty();
            if reported {
                return;
            }
            let page = CefString::from(&frame.url()).to_string();
            let mut visitor = IconLinkVisitor::new(
                browser.clone(),
                page,
                self.favicon.clone(),
                self.events.clone(),
            );
            frame.source(Some(&mut visitor));
        }

        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            blocking::hide(browser.as_deref(), frame.as_deref(), self.private);
            let Some(frame) = frame.filter(|f| f.is_main() != 0) else {
                return;
            };
            // Any committed document, error pages too, has a live renderer to ping.
            if let Some(browser) = browser {
                crate::tailors::on_load_start(browser);
                crate::link_ahead::browser::on_load_start(browser);
                crate::sign_in_guard::browser::committed(browser.identifier());
                hang::committed(browser.identifier());
                document_pip::opener_left(browser.identifier(), &self.events);
                process_sites::forget(browser.identifier());
                place::committed(browser.identifier(), frame);
                clock(browser.identifier(), |c| c.committed(Instant::now()));
                let step = steps(browser.identifier(), |s| s.committed(Instant::now()));
                step_done(&self.events, step);
            }
            // A new document: the last one's sound stopped with it. Load start comes
            // only for a new document, never for a same-page URL change such as
            // `history.pushState`, which leaves the sound playing.
            page_changed(&self.audible, &self.events);
            self.favicon
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .new_document();
            pip_page_changed(&self.events);
            // After a failed load Chromium commits its own error page. It is not a
            // new page, so the app keeps showing why the load failed.
            let url = CefString::from(&frame.url()).to_string();
            if crate::requests::is_error_page(&url) {
                return;
            }
            (self.events)(PageEvent::LoadStarted { url });
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            _error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            if frame.is_none_or(|f| f.is_main() == 0) {
                return;
            }
            let code = sys::cef_errorcode_t::from(error_code);
            // A newer navigation, a download or a 204 took over. Not a failure.
            if code == sys::cef_errorcode_t::ERR_ABORTED {
                return;
            }
            let url = failed_url.map(CefString::to_string).unwrap_or_default();
            let code = code as i32;
            tracing::info!(code, "page failed to load");
            (self.events)(PageEvent::LoadFailed { url, code });
        }

        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            if let Some(browser) = browser {
                let id = browser.identifier();
                if is_loading != 0 {
                    clock(id, |c| c.started(Instant::now()));
                } else {
                    crate::sign_in_guard::browser::stopped(browser);
                    ended(id);
                    step_done(&self.events, steps(id, |s| s.ended(Instant::now())));
                }
            }
            (self.events)(PageEvent::Loading {
                loading: is_loading != 0,
                can_go_back: can_go_back != 0,
                can_go_forward: can_go_forward != 0,
            });
        }
    }
}
