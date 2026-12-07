//! Asks the human, before the first window opens, whether to move tandem from its disk
//! image to Applications.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
use objc2_foundation::NSString;

use super::{relocate, runs_from_image, this_bundle};

/// When tandem runs from its disk image, offers to move it to Applications. Returns
/// true when it moved and the copy will open once this run quits, so the caller opens
/// no window and quits.
///
/// Call it on the main thread, before the first window. A background launch never asks.
pub(crate) fn offer_move() -> bool {
    let Some(bundle) = this_bundle() else {
        return false;
    };
    if !runs_from_image(&bundle) || crate::unattended::background() {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    tracing::info!(bundle = %bundle.display(), "running from a disk image, offering to move");
    if !ask(
        mtm,
        "Move tandem to Applications?",
        "tandem is running from its disk image. In Applications it can update itself, and it stays when the image is ejected.",
        &["Move to Applications", "Not now"],
    ) {
        tracing::info!("left on the disk image");
        return false;
    }
    let moved = relocate::move_to_applications(&bundle).and_then(|copy| {
        relocate::open_after_exit(&copy)?;
        Ok(copy)
    });
    match moved {
        Ok(copy) => {
            tracing::info!(copy = %copy.display(), "moved to Applications, opening the copy");
            true
        }
        Err(error) => {
            tracing::warn!(%error, "could not move tandem to Applications");
            ask(
                mtm,
                "tandem could not be moved",
                "Drag tandem from its disk image to the Applications folder, then open it from there.",
                &["OK"],
            );
            false
        }
    }
}

/// Shows a modal alert and returns whether the human chose the first button.
fn ask(mtm: MainThreadMarker, title: &str, detail: &str, buttons: &[&str]) -> bool {
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(detail));
    for button in buttons {
        alert.addButtonWithTitle(&NSString::from_str(button));
    }
    alert.runModal() == NSAlertFirstButtonReturn
}
