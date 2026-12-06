//! Request handler: blocked ads and trackers, Shift-clicked links, HTTP logins, broken
//! certificates, links to other apps, crashed pages and pages that stopped responding.
//!
//! Left without one, an embedded (Alloy style) browser cancels every login, refuses
//! every bad certificate without saying why, drops `mailto:` and app links, leaves a
//! crashed page blank for good, and waits on a hung page forever.

use super::*;
use crate::requests::{APP_SCHEME, TRUSTED, external_scheme};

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

/// The request's transition type, source and qualifiers, as plain bits. The `cef`
/// crate types it as an enum, which cannot hold a source with qualifiers.
fn transition_of(request: &Request) -> u32 {
    let raw = request.get_raw();
    // SAFETY: `raw` is the live request CEF handed this callback. The getter
    // returns a C enum, which is a `u32` on every platform CEF runs on, so reading
    // it as one keeps qualifier bits a Rust enum could not hold.
    unsafe {
        let Some(get) = (*raw).get_transition_type else {
            return u32::MAX;
        };
        let get: unsafe extern "C" fn(*mut sys::_cef_request_t) -> u32 = std::mem::transmute(get);
        get(raw)
    }
}

/// Asks the app whether `url` leaves the page's start page. False until the app
/// made the page a start point.
pub(super) fn leaves_start_page(slot: &StartPageSlot, url: &str) -> bool {
    let leaves = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    leaves.is_some_and(|leaves| leaves(url))
}

wrap_request_handler! {
    pub(super) struct EmbedRequestHandler {
        events: PageEvents,
        private: bool,
        start_page: StartPageSlot,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: ::std::os::raw::c_int,
            is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(request)) = (browser, request) else {
                return 0;
            };
            let url = CefString::from(&request.url()).to_string();
            let main_frame = frame.is_some_and(|f| f.is_main() != 0);
            let transition = transition_of(request);
            if main_frame {
                super::load::main_frame_requested(browser.identifier(), transition);
            }
            let click = crate::start_page::is_link_click(
                transition,
                user_gesture != 0,
                is_redirect != 0,
                main_frame,
            );
            if click && leaves_start_page(&self.start_page, &url) {
                tracing::debug!("link left a start page, opening it in a new tab");
                (self.events)(PageEvent::OpenTab(url));
                return 1;
            }
            let Some(scheme) = external_scheme(&url) else {
                if crate::new_page::opens_new_page(transition, is_redirect != 0, main_frame)
                    && !crate::ahead::holds(browser.identifier())
                {
                    tracing::debug!(transition = format!("{transition:#x}"), "page opening afresh");
                    (self.events)(PageEvent::Navigating(url));
                }
                return 0;
            };
            if scheme == APP_SCHEME {
                if main_frame {
                    tracing::info!("page went to a tandem link");
                    (self.events)(PageEvent::AppLink(url));
                }
                return 1;
            }
            if crate::ahead::refuse(browser.identifier(), crate::ahead::Holdback::OtherApp) {
                return 1;
            }
            tracing::info!(%scheme, "page asked to open another app");
            crate::prompts::ask_open_app(browser, &url, &scheme, user_gesture != 0);
            // Chromium cannot load it. Cancel, so the page stays where it was.
            1
        }

        // Blocked requests get a resource handler that cancels them, see `blocking`.
        // License requests get one that logs how they end, see `license_watch`.
        // Main documents get one that notes `no-store`, see `no_store`.
        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            // Never blocked: blocking spares documents.
            if let Some(ahead) =
                ahead_request::for_request(browser.as_deref(), frame.as_deref(), is_navigation != 0)
            {
                return Some(ahead);
            }
            no_store::for_request(frame.as_deref(), is_navigation != 0)
                .or_else(|| blocking::for_request(browser.as_deref(), request.as_deref(), self.private))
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
            if crate::ahead::refuse(browser.identifier(), crate::ahead::Holdback::Login) {
                return 0;
            }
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
                process_sites::forget(browser.identifier());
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
