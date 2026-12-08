//! Browser side of [`crate::renderer_sites`]: asks each frame that finishes loading
//! which process runs it, and notes the answer with the frame's site.

use super::*;
use crate::renderer_pid::{ASK_MESSAGE, PID_MESSAGE};
use crate::renderer_sites;

/// A frame finished loading. Asks its renderer for its process ID.
pub(super) fn ask(frame: &Frame) {
    let Some(mut ask) = process_message_create(Some(&CefString::from(ASK_MESSAGE))) else {
        return;
    };
    frame.send_process_message(ProcessId::RENDERER, Some(&mut ask));
}

/// The browser's main frame started a new document, its renderer ended, or it
/// closed. Its frames are forgotten until they answer again.
pub(super) fn forget(browser: i32) {
    renderer_sites::with(|frames| frames.forget(browser));
}

/// Notes a renderer's answer. Returns true if the message was one.
pub(super) fn on_process_message(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != PID_MESSAGE {
        return false;
    }
    let (Some(browser), Some(frame), Some(args)) = (browser, frame, message.argument_list()) else {
        return true;
    };
    let pid = args.int(0);
    let id = CefString::from(&frame.identifier()).to_string();
    let url = CefString::from(&frame.url()).to_string();
    let main = frame.is_main() != 0;
    renderer_sites::with(|frames| frames.note(browser.identifier(), &id, main, pid, &url));
    if main {
        super::quiet_neighbours::settle();
    }
    true
}
