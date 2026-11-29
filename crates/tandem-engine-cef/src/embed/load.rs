//! Load handler: loading state and history.

use super::*;

wrap_load_handler! {
    pub(super) struct EmbedLoadHandler {
        events: PageEvents,
        favicon: FaviconRequest,
        audible: PageAudio,
    }

    impl LoadHandler {
        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: i32,
        ) {
            if let Some(frame) = frame.as_deref() {
                watch_media(frame);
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
            let Some(frame) = frame.filter(|f| f.is_main() != 0) else {
                return;
            };
            // Any committed document, error pages too, has a live renderer to ping.
            if let Some(browser) = browser {
                hang::committed(browser.identifier());
            }
            // A new document: the last one's sound stopped with it. Load start comes
            // only for a new document, never for a same-page URL change such as
            // `history.pushState`, which leaves the sound playing.
            page_changed(&self.audible, &self.events);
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
            _browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            (self.events)(PageEvent::Loading {
                loading: is_loading != 0,
                can_go_back: can_go_back != 0,
                can_go_forward: can_go_forward != 0,
            });
        }
    }
}
