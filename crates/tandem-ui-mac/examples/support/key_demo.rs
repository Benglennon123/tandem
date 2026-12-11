//! The alerts tandem shows when it starts without its key, for pictures of them.

use objc2::rc::Retained;
use objc2::{AnyThread as _, MainThreadMarker};
use objc2_app_kit::{
    NSAlert, NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSAutoresizingMaskOptions, NSColor, NSImage, NSTextField, NSWindowOrderingMode,
};
use objc2_foundation::NSString;
use tandem_ui_mac::mac::key_alert;
use tandem_ui_mac::model::key_notice::{self, KeyNotice};

/// The website's copy of the app icon, from this crate.
const ICON: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../site/public/apple-touch-icon.png"
);

/// The notice a `--demo` name asks for.
pub(crate) fn notice(demo: &str) -> Option<KeyNotice> {
    match demo {
        "key-unreachable" => Some(key_notice::unreachable()),
        "key-lost" => Some(key_notice::lost(false)),
        "key-lost-passwords" => Some(key_notice::lost(true)),
        _ => None,
    }
}

/// The alert for `notice`, laid out but never shown.
#[allow(unsafe_code)]
pub(crate) fn alert(
    mtm: MainThreadMarker,
    app: &NSApplication,
    notice: &KeyNotice,
    dark: Option<bool>,
) -> Retained<NSAlert> {
    // SAFETY: these are constants AppKit exports.
    let name = unsafe {
        if dark == Some(true) {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    app.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    let alert = key_alert(mtm, notice);
    // An example has no bundle, so AppKit would show a folder.
    let icon = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(ICON));
    // SAFETY: the image is a valid one, or none.
    unsafe { alert.setIcon(icon.as_deref()) };
    // The window draws its background outside the content a snapshot takes.
    if let Some(view) = alert.window().contentView() {
        let back = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        back.setFrame(view.bounds());
        back.setDrawsBackground(true);
        back.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
        back.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view.addSubview_positioned_relativeTo(&back, NSWindowOrderingMode::Below, None);
    }
    alert.layout();
    alert
}
