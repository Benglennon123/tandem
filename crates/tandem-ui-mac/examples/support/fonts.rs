//! Registers the brand faces the app bundle ships, so the example draws in
//! Geist as the app does. The bundle names its font folder in
//! `ATSApplicationFontsPath`. An example has no bundle, so it registers the
//! files itself, for this process only.

use objc2_core_foundation::CFURL;
use objc2_core_text::{CTFontManagerRegisterFontsForURL, CTFontManagerScope};
use std::path::Path;

/// The bundle's font folder, from this crate.
const FONTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../apps/tandem-shell/bundle/Fonts"
);

/// Registers every font file in the bundle's font folder for this process.
pub(crate) fn register() {
    let Ok(entries) = std::fs::read_dir(Path::new(FONTS)) else {
        tracing::warn!(
            dir = FONTS,
            "bundled fonts not found; drawing in the fallback faces"
        );
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_none_or(|ext| ext != "ttf") {
            continue;
        }
        let Some(url) = CFURL::from_file_path(&path) else {
            continue;
        };
        // CoreText has no safe binding for this call.
        // SAFETY: a null error pointer is allowed.
        #[allow(unsafe_code)]
        let ok = unsafe {
            CTFontManagerRegisterFontsForURL(
                &url,
                CTFontManagerScope::Process,
                std::ptr::null_mut(),
            )
        };
        if !ok {
            tracing::warn!(path = %path.display(), "font not registered");
        }
    }
}
