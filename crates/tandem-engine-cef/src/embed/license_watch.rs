//! Resource handler for DRM license requests: logs how each one ended.
//!
//! The request handler hands one out only for requests that
//! [`crate::drm::license_host`] takes for a license request, so other requests
//! pay nothing. It changes nothing about the request. It logs the host, the HTTP
//! status and the size of the answer under `tandem::drm`, never the URL or the
//! license. A refused license shows as a 4xx or 5xx status here, and is reported as
//! [`PageEvent::ProtectedMediaRefused`]. That runs on CEF's IO thread, which page
//! events allow: the app's receiver moves them to the UI thread.

use super::*;

wrap_resource_request_handler! {
    pub(super) struct LicenseWatch {
        host: String,
        events: PageEvents,
    }

    impl ResourceRequestHandler {
        // cef-rs defaults this to cancel. Every request must go on unchanged.
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            ReturnValue::CONTINUE
        }

        fn on_resource_load_complete(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            response: Option<&mut Response>,
            status: UrlrequestStatus,
            received_content_length: i64,
        ) {
            let http = response.map_or(0, |r| r.status());
            let request = sys::cef_urlrequest_status_t::from(status) as i32;
            if crate::drm::refuses(http) {
                (self.events)(PageEvent::ProtectedMediaRefused);
            }
            if !(200..300).contains(&http) {
                tracing::warn!(
                    target: "tandem::drm",
                    host = %self.host,
                    http,
                    request,
                    bytes = received_content_length,
                    "license request refused"
                );
            } else {
                tracing::info!(
                    target: "tandem::drm",
                    host = %self.host,
                    http,
                    bytes = received_content_length,
                    "license request answered"
                );
            }
        }
    }
}

/// A watch for `request` if it looks like a license request.
pub(super) fn for_request(
    request: Option<&mut Request>,
    events: &PageEvents,
) -> Option<ResourceRequestHandler> {
    let request = request?;
    let method = CefString::from(&request.method()).to_string();
    if !method.eq_ignore_ascii_case("POST") {
        return None;
    }
    let url = CefString::from(&request.url()).to_string();
    let host = crate::drm::license_host(&url, &method)?;
    Some(LicenseWatch::new(host, events.clone()))
}
