//! The pointer's look, for views that set it themselves.

use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

/// A pointer look.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Cursor {
    /// The plain arrow.
    Arrow,
    /// Left and right arrows: something drags sideways.
    Resize,
    /// Up and down arrows: something drags up or down.
    ResizeUpDown,
}

/// Sets the pointer's look. `NSCursor` is reached through the runtime, as the
/// app kit bindings are built without it. Call it on the main thread.
pub(crate) fn set_cursor(cursor: Cursor) {
    let cls = class!(NSCursor);
    // SAFETY: both are NSCursor class methods taking no arguments and returning
    // a shared cursor, and `set` takes none. Runs on the main thread.
    unsafe {
        let shared: *mut AnyObject = match cursor {
            Cursor::Arrow => msg_send![cls, arrowCursor],
            Cursor::Resize => msg_send![cls, resizeLeftRightCursor],
            Cursor::ResizeUpDown => msg_send![cls, resizeUpDownCursor],
        };
        if let Some(shared) = shared.as_ref() {
            let () = msg_send![shared, set];
        }
    }
}
