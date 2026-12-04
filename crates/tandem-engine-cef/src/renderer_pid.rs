//! Renderer side of [`crate::renderer_sites`]: answers the browser's question of
//! which process runs a frame, from inside that process.

use cef::*;

/// Process message the browser sends a frame when it finishes loading. No arguments.
pub(crate) const ASK_MESSAGE: &str = "tandem.pid?";

/// Process message the renderer answers with. One int argument: its process ID.
pub(crate) const PID_MESSAGE: &str = "tandem.pid";

/// Answers the question. Returns true if the message was one.
pub(crate) fn on_process_message(frame: Option<&Frame>, message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != ASK_MESSAGE {
        return false;
    }
    let Some(frame) = frame else {
        return true;
    };
    let Some(mut answer) = process_message_create(Some(&CefString::from(PID_MESSAGE))) else {
        return true;
    };
    if let Some(list) = answer.argument_list() {
        list.set_int(0, i32::try_from(std::process::id()).unwrap_or(0));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut answer));
    true
}
