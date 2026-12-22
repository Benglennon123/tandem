//! Reads one short string from inside a page's main frame, renderer side.
//!
//! The browser asks with a process message and the renderer answers with one, so a
//! human's page never keeps a DevTools session. [`crate::place`],
//! [`crate::frame_check`] and [`crate::edge`] each own a question.

use cef::*;

/// Runs `script` in the frame's page and returns the string it ends in. `None` when
/// the page cannot run it, or it gave something else.
pub(crate) fn read(frame: &Frame, script: &str) -> Option<String> {
    let context = frame.v8_context()?;
    if context.is_valid() == 0 || context.enter() == 0 {
        return None;
    }
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(script)),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
    let text = retval
        .filter(|v| v.is_string() != 0)
        .map(|v| CefString::from(&v.string_value()).to_string());
    context.exit();
    text
}
