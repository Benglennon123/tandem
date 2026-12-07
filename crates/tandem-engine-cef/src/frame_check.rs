//! The check before a frame capture, renderer side: answers from inside the main
//! frame whether the page is at its top and holds a secret field in use. A
//! process message, not DevTools, so the page's renderer keeps no DevTools
//! session. The rules are in [`crate::frame_guard`], the browser side in
//! `embed::frame_check`.

use cef::*;

use crate::frame_guard::CHECK_SCRIPT;

/// Process message the browser sends a main frame before a capture. No arguments.
pub(crate) const ASK_MESSAGE: &str = "tandem.frame?";

/// Process message the renderer answers with: the check script's answer as a
/// string, empty when the script could not run.
pub(crate) const ANSWER_MESSAGE: &str = "tandem.frame";

/// Answers the browser's check from inside the main frame. Returns true if the
/// message was one.
pub(crate) fn on_process_message(frame: Option<&Frame>, message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != ASK_MESSAGE {
        return false;
    }
    let Some(frame) = frame.filter(|f| f.is_main() != 0) else {
        return true;
    };
    let answer = frame
        .v8_context()
        .filter(|c| c.is_valid() != 0 && c.enter() != 0)
        .map(|context| {
            let (mut retval, mut exception) = (None, None);
            context.eval(
                Some(&CefString::from(CHECK_SCRIPT)),
                None,
                0,
                Some(&mut retval),
                Some(&mut exception),
            );
            let text = retval
                .filter(|v| v.is_string() != 0)
                .map(|v| CefString::from(&v.string_value()).to_string());
            context.exit();
            text.unwrap_or_default()
        })
        .unwrap_or_default();
    let Some(mut reply) = process_message_create(Some(&CefString::from(ANSWER_MESSAGE))) else {
        return true;
    };
    if let Some(list) = reply.argument_list() {
        list.set_string(0, Some(&CefString::from(answer.as_str())));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut reply));
    true
}
