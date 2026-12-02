//! Request handler: blocked ads and trackers, Shift-clicked links, HTTP logins, broken
//! certificates, links to other apps, crashed pages and pages that stopped responding.
//!
//! Left without one, an embedded (Alloy style) browser cancels every login, refuses
//! every bad certificate without saying why, drops `mailto:` and app links, leaves a
//! crashed page blank for good, and waits on a hung page forever.

use super::*;
use crate::requests::{TRUSTED, external_scheme};

// The app words an ended page from these numbers. See
// `tandem_ui_mac::model::problem::termination`, which must match.
const _: () = {
    use sys::cef_termination_status_t as Ts;
    assert!(Ts::TS_ABNORMAL_TERMINATION as i32 == 0);
    assert!(Ts::TS_PROCESS_WAS_KILLED as i32 == 1);
    assert!(Ts::TS_PROCESS_CRASHED as i32 == 2);
    assert!(Ts::TS_PROCESS_OOM as i32 == 3);
    assert!(Ts::TS_LAUNCH_FAILED as i32 == 4);
    assert!(Ts::TS_INTEGRITY_FAILURE as i32 == 5);
};

wrap_request_handler! {
    pub(super) struct EmbedRequestHandler {
        events: PageEvents,
        private: bool,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(request)) = (browser, request) else {
                return 0;
            };
            let url = CefString::from(&request.url()).to_string();
            let Some(scheme) = external_scheme(&url) else {
                return 0;
            };
            tracing::info!(%scheme, "page asked to open another app");
            crate::prompts::ask_open_app(browser, &url, &scheme, user_gesture != 0);
            // Chromium cannot load it. Cancel, so the page stays where it was.
            1
        }

        // Blocked requests get a resource handler that cancels them, see `blocking`.
        // License requests get one that logs how they end, see `license_watch`.
        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            blocking::for_request(browser.as_deref(), request.as_deref(), self.private)
                .or_else(|| license_watch::for_request(request, &self.events))
        }

        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // A Shift-clicked link. Preview it in a Glance instead of a new window.
            let url = target_url.map(CefString::to_string).unwrap_or_default();
            if url.is_empty() || !crate::popup::wants_glance(target_disposition, user_gesture) {
                return 0;
            }
            (self.events)(PageEvent::Glance(url));
            1
        }

        fn auth_credentials(
            &self,
            browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            is_proxy: ::std::os::raw::c_int,
            host: Option<&CefString>,
            _port: ::std::os::raw::c_int,
            realm: Option<&CefString>,
            _scheme: Option<&CefString>,
            callback: Option<&mut AuthCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(callback)) = (browser, callback) else {
                return 0;
            };
            let host = host.map(CefString::to_string).unwrap_or_default();
            let realm = realm.map(CefString::to_string).unwrap_or_default();
            let asked = crate::prompts::ask_login(browser, &host, &realm, is_proxy != 0, callback);
            i32::from(asked)
        }

        fn on_certificate_error(
            &self,
            _browser: Option<&mut Browser>,
            cert_error: Errorcode,
            request_url: Option<&CefString>,
            _ssl_info: Option<&mut Sslinfo>,
            callback: Option<&mut Callback>,
        ) -> ::std::os::raw::c_int {
            let url = request_url.map(CefString::to_string).unwrap_or_default();
            let code = sys::cef_errorcode_t::from(cert_error) as i32;
            match callback {
                Some(callback) if TRUSTED.is_trusted(&url) => {
                    tracing::info!(code, "certificate accepted earlier this session");
                    callback.cont();
                    1
                }
                // Cancel. The load fails with the certificate error, and the chrome
                // explains it and offers a way through. See `PageEvent::LoadFailed`.
                _ => {
                    tracing::warn!(code, "certificate refused");
                    0
                }
            }
        }

        fn on_render_process_unresponsive(
            &self,
            browser: Option<&mut Browser>,
            callback: Option<&mut UnresponsiveProcessCallback>,
        ) -> ::std::os::raw::c_int {
            i32::from(hang::chromium_unresponsive(browser.as_deref(), callback.as_deref()))
        }

        fn on_render_process_responsive(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                hang::chromium_responsive(browser.identifier());
            }
        }

        fn on_render_process_terminated(
            &self,
            browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: ::std::os::raw::c_int,
            error_string: Option<&CefString>,
        ) {
            let status = sys::cef_termination_status_t::from(status) as i32;
            if let Some(browser) = browser {
                hang::ended(browser.identifier());
            }
            if is_quitting() {
                return;
            }
            let why = error_string.map(CefString::to_string).unwrap_or_default();
            tracing::warn!(status, error_code, %why, "page process ended");
            (self.events)(PageEvent::Crashed { status, exit_code: error_code });
        }
    }
}
