//! CEF client and handlers for one top level [`super::PageHandle`] window.

use std::sync::{Arc, atomic::Ordering};

use cef::*;

use super::{BROWSERS, PageShared, lock};

wrap_client! {
    pub(super) struct PageClient {
        shared: Arc<PageShared>,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PageDisplayHandler::new(self.shared.clone()))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PageLifeSpanHandler::new(self.shared.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PageLoadHandler::new(self.shared.clone()))
        }

        #[cfg(target_os = "macos")]
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(crate::prompts::dialog_handler(self.shared.owner.clone()))
        }

        #[cfg(target_os = "macos")]
        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(crate::prompts::permission_handler(self.shared.owner.clone()))
        }

        #[cfg(target_os = "macos")]
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            i32::from(crate::prompts::on_process_message(frame.as_deref(), message.as_deref()))
        }
    }
}

wrap_display_handler! {
    struct PageDisplayHandler {
        shared: Arc<PageShared>,
    }

    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let window = browser_view_get_for_browser(browser).and_then(|v| v.window());
            if let Some(window) = window {
                window.set_title(title);
            }
        }
    }
}

wrap_life_span_handler! {
    struct PageLifeSpanHandler {
        shared: Arc<PageShared>,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser.cloned() else {
                return;
            };
            let id = browser.identifier();
            BROWSERS.with(|b| b.borrow_mut().insert(id, browser));
            // The first browser on this client is the page. Later ones are its popups.
            let mut owner = lock(&self.shared.browser_id);
            if owner.is_none() {
                *owner = Some(id);
                if let Some(created) = lock(&self.shared.created).take() {
                    let _ = created.send(id);
                }
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else {
                return;
            };
            let id = browser.identifier();
            if self.shared.owns(browser) {
                self.shared.finish(&Err("page closed".to_owned()));
                self.shared.closed.send_replace(true);
                tracing::info!(browser = id, "cef page closed");
            }
            let empty = BROWSERS.with(|b| {
                let mut b = b.borrow_mut();
                b.remove(&id);
                b.is_empty()
            });
            if empty {
                // Last window gone. End the message loop so the app can shut down.
                quit_message_loop();
            }
        }
    }
}

wrap_load_handler! {
    struct PageLoadHandler {
        shared: Arc<PageShared>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: i32,
            _can_go_back: i32,
            _can_go_forward: i32,
        ) {
            let Some(browser) = browser else {
                return;
            };
            if !self.shared.owns(browser) {
                return;
            }
            if is_loading != 0 {
                self.shared.started.store(true, Ordering::SeqCst);
                return;
            }
            if !self.shared.started.swap(false, Ordering::SeqCst) {
                return;
            }
            let result = match lock(&self.shared.error).take() {
                Some(reason) => Err(reason),
                None => Ok(browser
                    .main_frame()
                    .map(|f| CefString::from(&f.url()).to_string())
                    .unwrap_or_default()),
            };
            self.shared.finish(&result);
        }

        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let (Some(browser), Some(frame)) = (browser, frame) else {
                return;
            };
            if self.shared.owns(browser) && frame.is_main() != 0 {
                self.shared.started.store(true, Ordering::SeqCst);
            }
        }

        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let (Some(browser), Some(frame)) = (browser, frame) else {
                return;
            };
            if !self.shared.owns(browser) || frame.is_main() == 0 {
                return;
            }
            let code = sys::cef_errorcode_t::from(error_code);
            // Aborted loads are usually a newer navigation taking over.
            if code == sys::cef_errorcode_t::ERR_ABORTED {
                return;
            }
            let text = error_text.map(CefString::to_string).unwrap_or_default();
            let url = failed_url.map(CefString::to_string).unwrap_or_default();
            tracing::warn!(url, error = %text, "cef load failed");
            *lock(&self.shared.error) = Some(text);
        }
    }
}
