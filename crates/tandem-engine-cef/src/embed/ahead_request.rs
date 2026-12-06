//! The main request of a page loading ahead says so, with `Sec-Purpose`.
//! See [`crate::ahead`].

use super::*;
use crate::ahead::{PURPOSE_HEADER, holds};

wrap_resource_request_handler! {
    pub(super) struct AheadPurpose {}

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            if let Some(request) = request {
                let (name, value) = PURPOSE_HEADER;
                request.set_header_by_name(
                    Some(&CefString::from(name)),
                    Some(&CefString::from(value)),
                    1,
                );
            }
            ReturnValue::CONTINUE
        }

        fn on_resource_response(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            response: Option<&mut Response>,
        ) -> ::std::os::raw::c_int {
            super::no_store::record(browser.as_deref(), response.as_deref());
            0
        }
    }
}

/// The handler for a main frame navigation of a page loading ahead, else `None`.
pub(super) fn for_request(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    is_navigation: bool,
) -> Option<ResourceRequestHandler> {
    let main = frame.is_some_and(|f| f.is_main() != 0);
    let ahead = browser.is_some_and(|b| holds(b.identifier()));
    (is_navigation && main && ahead).then(AheadPurpose::new)
}
