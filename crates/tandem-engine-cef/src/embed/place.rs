//! Browser side of [`crate::place`]: asks a hidden page where it was scrolled,
//! reports the answer, and scrolls a reloaded page back.

use std::cell::RefCell;
use std::collections::HashMap;

use super::*;
use crate::place::{ASK_MESSAGE, PLACE_MESSAGE, Place};

thread_local! {
    /// The place each new browser returns to on its first commit, by browser ID.
    /// UI thread only.
    static RETURNS: RefCell<HashMap<i32, Place>> = RefCell::new(HashMap::new());
}

/// Asks the browser's main frame where it is scrolled. The answer comes back as
/// [`PageEvent::Place`].
pub(super) fn ask(browser: &Browser) {
    let Some(frame) = browser.main_frame() else {
        return;
    };
    let Some(mut ask) = process_message_create(Some(&CefString::from(ASK_MESSAGE))) else {
        return;
    };
    frame.send_process_message(ProcessId::RENDERER, Some(&mut ask));
}

/// The browser's next commit scrolls back to `place`, if it is the same URL.
pub(super) fn return_to(browser: i32, place: Place) {
    RETURNS.with(|r| r.borrow_mut().insert(browser, place));
}

/// A new document committed in the browser's main frame. The first one after
/// [`return_to`] scrolls back, if it is the page the place was read on. Any later
/// commit, such as a link the human followed, starts at the top as usual.
pub(super) fn committed(browser: i32, frame: &Frame) {
    let Some(place) = RETURNS.with(|r| r.borrow_mut().remove(&browser)) else {
        return;
    };
    let url = CefString::from(&frame.url()).to_string();
    if url != place.url {
        return;
    }
    frame.execute_java_script(
        Some(&CefString::from(place.restore_script().as_str())),
        Some(&CefString::from(url.as_str())),
        0,
    );
}

/// Forgets a closed browser's place.
pub(super) fn forget(browser: i32) {
    RETURNS.with(|r| r.borrow_mut().remove(&browser));
}

/// Reports a renderer's answer. Returns true if the message was one.
pub(super) fn on_process_message(
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
    events: &PageEvents,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != PLACE_MESSAGE {
        return false;
    }
    let (Some(frame), Some(args)) = (frame, message.argument_list()) else {
        return true;
    };
    if frame.is_main() == 0 {
        return true;
    }
    let url = CefString::from(&args.string(0)).to_string();
    events(PageEvent::Place(Place::new(
        url,
        args.double(1),
        args.double(2),
    )));
    true
}
