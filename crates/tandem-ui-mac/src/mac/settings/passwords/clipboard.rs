//! Puts a password on the clipboard and takes it off again.
//!
//! It is marked as password managers mark theirs, so clipboard managers skip it and,
//! with CEF patch 0014, tabs agents hold cannot read it. It stays on this Mac, off the
//! clipboard other devices share.

use std::cell::Cell;

use block2::RcBlock;
use objc2_app_kit::{NSPasteboard, NSPasteboardContentsOptions, NSPasteboardTypeString};
use objc2_foundation::{NSData, NSString, NSTimer};

use crate::model::passwords::CLIPBOARD;

/// How password managers mark what others should not keep. See nspasteboard.org.
const CONCEALED: &str = "org.nspasteboard.ConcealedType";

thread_local! {
    /// The clipboard's change count after our last password. Any later copy moves it.
    static OURS: Cell<Option<isize>> = const { Cell::new(None) };
}

/// Puts `password` on `board`, marked. Returns false if it failed.
fn put(board: &NSPasteboard, password: &str) -> bool {
    board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    // The mark goes first, so the password is never there without it.
    board.setData_forType(Some(&NSData::new()), &NSString::from_str(CONCEALED))
        // SAFETY: reading an immutable framework constant.
        && board.setString_forType(&NSString::from_str(password), unsafe {
            NSPasteboardTypeString
        })
}

/// Copies `password` and clears it after [`CLIPBOARD`], unless something else was
/// copied since. Main thread only.
pub(super) fn copy(password: &str) -> bool {
    let board = NSPasteboard::generalPasteboard();
    if !put(&board, password) {
        tracing::warn!("could not copy a password");
        board.clearContents();
        return false;
    }
    let count = board.changeCount();
    OURS.with(|o| o.set(Some(count)));
    let block = RcBlock::new(move |_| {
        // A newer password has its own timer.
        if OURS.with(Cell::get) == Some(count) {
            clear();
        }
    });
    // SAFETY: the timer runs on this run loop, the main one, and the block captures a
    // number.
    unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(
            CLIPBOARD.as_secs_f64(),
            false,
            &block,
        );
    }
    true
}

/// Takes our password off the clipboard, if it is still there. Runs when tandem quits
/// too. Main thread only.
pub(crate) fn clear() {
    let Some(count) = OURS.with(Cell::take) else {
        return;
    };
    let board = NSPasteboard::generalPasteboard();
    if board.changeCount() == count {
        board.clearContents();
        tracing::info!("password cleared from the clipboard");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // On a board of its own, never the human's clipboard.
    #[test]
    fn a_copied_password_is_marked_as_one() {
        let board = NSPasteboard::pasteboardWithUniqueName();
        assert!(put(&board, "made-up"));
        let types: Vec<String> = board
            .types()
            .map(|t| t.iter().map(|t| t.to_string()).collect())
            .unwrap_or_default();
        assert!(types.iter().any(|t| t == CONCEALED), "{types:?}");
        // SAFETY: reading an immutable framework constant.
        let text = board.stringForType(unsafe { NSPasteboardTypeString });
        assert_eq!(text.map(|t| t.to_string()).as_deref(), Some("made-up"));
        board.clearContents();
    }
}
