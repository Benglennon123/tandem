//! Ad blocking in every tab: cancels the requests the app's [`RequestFilter`] blocks,
//! and adds its hiding stylesheet to each document as it starts.
//!
//! The request handlers of tabs and popups ask [`for_request`] on CEF's IO thread. A
//! blocked request gets a resource handler that cancels it, and other requests get
//! none from here, so they pay one call to the filter. A top-level page is never
//! blocked. The load handlers call [`hide`] on the UI thread when a frame starts a
//! document. See ADR 0048.
//!
//! [`RequestFilter`]: crate::filter::RequestFilter

use super::*;
use crate::filter::{self, FilteredRequest};

// `filter::kind_from_cef` maps CEF's resource types by number.
const _: () = {
    use sys::cef_resource_type_t as Rt;
    assert!(Rt::RT_MAIN_FRAME as i32 == 0);
    assert!(Rt::RT_SUB_FRAME as i32 == 1);
    assert!(Rt::RT_SCRIPT as i32 == 3);
    assert!(Rt::RT_IMAGE as i32 == 4);
    assert!(Rt::RT_FAVICON as i32 == 12);
    assert!(Rt::RT_XHR as i32 == 13);
    assert!(Rt::RT_PING as i32 == 14);
    assert!(Rt::RT_SERVICE_WORKER as i32 == 15);
    assert!(Rt::RT_CSP_REPORT as i32 == 16);
    assert!(Rt::RT_NAVIGATION_PRELOAD_SUB_FRAME as i32 == 20);
};

wrap_resource_request_handler! {
    struct Blocked {}

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            ReturnValue::CANCEL
        }
    }
}

/// A handler that cancels `request` if the filter blocks it, else `None`.
pub(super) fn for_request(
    browser: Option<&Browser>,
    request: Option<&Request>,
    private: bool,
) -> Option<ResourceRequestHandler> {
    let filter = filter::filter()?;
    let (browser, request) = (browser?, request?);
    let kind =
        filter::kind_from_cef(sys::cef_resource_type_t::from(request.resource_type()) as i32);
    if kind == tandem_core::ResourceKind::Document {
        return None;
    }
    let url = CefString::from(&request.url()).to_string();
    if !filter::is_web(&url) {
        return None;
    }
    let page_url = page_url(browser);
    let method = CefString::from(&request.method()).to_string();
    let asked = FilteredRequest {
        url: &url,
        kind,
        method: &method,
        page_url: &page_url,
        private,
    };
    if !filter.blocks(&asked) {
        return None;
    }
    tracing::trace!(target: "tandem::adblock", kind = kind.filter_name(), %url, "request blocked");
    Some(Blocked::new())
}

/// Adds the filter's hiding stylesheet to the document `frame` starts.
pub(super) fn hide(browser: Option<&Browser>, frame: Option<&Frame>, private: bool) {
    let (Some(filter), Some(browser), Some(frame)) = (filter::filter(), browser, frame) else {
        return;
    };
    let frame_url = CefString::from(&frame.url()).to_string();
    if !filter::is_web(&frame_url) {
        return;
    }
    let page_url = page_url(browser);
    let Some(css) = filter.hiding_css(&frame_url, &page_url, private) else {
        return;
    };
    let script = filter::hiding_script(&css);
    frame.execute_java_script(
        Some(&CefString::from(script.as_str())),
        Some(&CefString::from(frame_url.as_str())),
        0,
    );
}

/// The URL of the tab's top page.
fn page_url(browser: &Browser) -> String {
    browser
        .main_frame()
        .map(|f| CefString::from(&f.url()).to_string())
        .unwrap_or_default()
}

// The request handler of a popup: blocking only. Tabs block through their own.
wrap_request_handler! {
    pub(crate) struct PopupRequests {
        private: bool,
    }

    impl RequestHandler {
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
            for_request(browser.as_deref(), request.as_deref(), self.private)
        }
    }
}

// The load handler of a popup: hiding, and the sign-in guard.
wrap_load_handler! {
    pub(crate) struct PopupLoads {
        private: bool,
    }

    impl LoadHandler {
        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            hide(browser.as_deref(), frame.as_deref(), self.private);
            if let (Some(browser), true) = (browser, frame.is_some_and(|f| f.is_main() != 0)) {
                crate::sign_in_guard::browser::committed(browser.identifier());
            }
        }

        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: i32,
            _can_go_back: i32,
            _can_go_forward: i32,
        ) {
            if let (Some(browser), 0) = (browser, is_loading) {
                crate::sign_in_guard::browser::stopped(browser);
            }
        }
    }
}
