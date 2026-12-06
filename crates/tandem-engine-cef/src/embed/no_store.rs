//! Which browsers show a page whose main document said `Cache-Control:
//! no-store`, so its last frame is never captured. See [`crate::frame_guard`].
//!
//! The request handler hands a [`NoStoreWatch`] to each main frame navigation.
//! It changes nothing about the request. When the response arrives, on CEF's IO
//! thread, it records whether that document forbids storing. A page loaded
//! ahead records through the same [`record`], from its own handler.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use super::*;
use crate::frame_guard::forbids_storing;

/// Browsers whose current main document said `no-store`.
static MARKED: Mutex<Option<HashSet<i32>>> = Mutex::new(None);

wrap_resource_request_handler! {
    pub(super) struct NoStoreWatch {}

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

        fn on_resource_response(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            response: Option<&mut Response>,
        ) -> ::std::os::raw::c_int {
            record(browser.as_deref(), response.as_deref());
            0
        }
    }
}

/// A watch for a main frame navigation, or `None` for anything else.
pub(super) fn for_request(
    frame: Option<&Frame>,
    is_navigation: bool,
) -> Option<ResourceRequestHandler> {
    let main = frame.is_some_and(|f| f.is_main() != 0);
    (is_navigation && main).then(NoStoreWatch::new)
}

/// Records whether `response`, a main document `browser` received, forbids
/// storing. A redirect's response is followed by the final one.
pub(super) fn record(browser: Option<&Browser>, response: Option<&Response>) {
    let (Some(browser), Some(response)) = (browser, response) else {
        return;
    };
    let header = response.header_by_name(Some(&CefString::from("Cache-Control")));
    let no_store = forbids_storing(&CefString::from(&header).to_string());
    let id = browser.identifier();
    let mut marked = MARKED.lock().unwrap_or_else(PoisonError::into_inner);
    let set = marked.get_or_insert_with(HashSet::new);
    if no_store {
        set.insert(id);
    } else {
        set.remove(&id);
    }
}

/// True when the browser's current main document said `no-store`.
pub(super) fn marked(id: i32) -> bool {
    MARKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|set| set.contains(&id))
}

/// Forgets a closed browser.
pub(super) fn forget(id: i32) {
    if let Some(set) = MARKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
    {
        set.remove(&id);
    }
}
