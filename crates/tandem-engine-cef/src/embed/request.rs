//! Request handler: Shift-clicked links, HTTP logins, broken certificates, links to other apps and
//! crashed pages.
//!
//! Left without one, an embedded (Alloy style) browser cancels every login, refuses
//! every bad certificate without saying why, drops `mailto:` and app links, and
//! leaves a crashed page blank for good.

use super::*;
use crate::requests::{TRUSTED, external_scheme};

wrap_request_handler! {
    pub(super) struct EmbedRequestHandler {
        events: PageEvents,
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

        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: ::std::os::raw::c_int,
            _error_string: Option<&CefString>,
        ) {
            let status = sys::cef_termination_status_t::from(status) as i32;
            if is_quitting() {
                return;
            }
            tracing::warn!(status, error_code, "page process ended");
            (self.events)(PageEvent::Crashed);
        }
    }
}
