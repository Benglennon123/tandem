//! Browser side of [`crate::edge`]: asks a page what color it shows at a point and
//! reports the answer.

use super::*;
use crate::edge::{ASK_MESSAGE, COLOR_MESSAGE, EdgePoint};

/// Asks the browser's main frame. The answer comes back as [`PageEvent::EdgeColor`].
pub(super) fn ask(browser: &Browser, point: EdgePoint, canvas: u32) {
    let Some(frame) = browser.main_frame() else {
        return;
    };
    let Some(mut ask) = process_message_create(Some(&CefString::from(ASK_MESSAGE))) else {
        return;
    };
    if let Some(list) = ask.argument_list() {
        list.set_double(0, point.x);
        list.set_double(1, point.y);
        list.set_double(2, point.height);
        list.set_int(3, canvas.cast_signed());
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut ask));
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
    if CefString::from(&message.name()).to_string() != COLOR_MESSAGE {
        return false;
    }
    let (Some(frame), Some(args)) = (frame, message.argument_list()) else {
        return true;
    };
    if frame.is_main() != 0 {
        events(PageEvent::EdgeColor(
            args.int(0).cast_unsigned() & 0x00FF_FFFF,
        ));
    }
    true
}
