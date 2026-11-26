//! Load handler: loading state and history.

use super::*;

wrap_load_handler! {
    pub(super) struct EmbedLoadHandler {
        events: PageEvents,
        favicon: FaviconRequest,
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
