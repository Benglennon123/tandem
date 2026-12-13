//! Pictures of the companies a page names: another app's own icon, and a site's
//! icon for a menu item. The icon is the company's real one, from macOS or from
//! the site, never a copy kept in tandem.

use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSWorkspace};
use objc2_foundation::{NSData, NSSize, NSString};

/// The icon of the app with `bundle_id`, as Finder shows it, at `size` points.
/// `None` when the app is not on this Mac.
pub(super) fn app_icon(bundle_id: &str, size: f64) -> Option<Retained<NSImage>> {
    let workspace = NSWorkspace::sharedWorkspace();
    let url = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
    let path = url.path()?;
    let icon = workspace.iconForFile(&path);
    icon.setSize(NSSize::new(size, size));
    Some(icon)
}

/// A site icon's bytes as an image `size` points square. `None` when they are not
/// an image.
pub(super) fn site_image(bytes: &[u8], size: f64) -> Option<Retained<NSImage>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
    image.setSize(NSSize::new(size, size));
    Some(image)
}
