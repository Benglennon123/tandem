//! The hang watch, renderer side: answers each ping from the browser.
//!
//! The answer goes out from the renderer's main thread, the one that runs the
//! page's scripts. A page stuck in a script cannot answer, which is what the
//! browser side, `embed::hang`, watches for. See [`crate::hang_watch`].

use cef::*;

/// Process message the browser sends a visible page. One int argument: its number.
pub(crate) const PING_MESSAGE: &str = "tandem.ping";

/// Process message the renderer answers with, carrying the ping's number.
pub(crate) const PONG_MESSAGE: &str = "tandem.pong";

/// Answers a ping. Returns true if the message was one.
pub(crate) fn on_process_message(frame: Option<&Frame>, message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != PING_MESSAGE {
        return false;
    }
    let (Some(frame), Some(args)) = (frame, message.argument_list()) else {
        return true;
    };
    let Some(mut pong) = process_message_create(Some(&CefString::from(PONG_MESSAGE))) else {
        return true;
    };
    if let Some(list) = pong.argument_list() {
        list.set_int(0, args.int(0));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut pong));
    true
}
