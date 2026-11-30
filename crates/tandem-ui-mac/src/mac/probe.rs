//! The visual probe: what tandem has on screen, written to files, for checks that
//! run with nobody at the Mac.
//!
//! With `TANDEM_PROBE_DIR` set, the app writes, a set time after launch, each of its
//! windows as a PNG and every window and view as `probe.json`. It draws its own
//! views, so it needs no screen recording permission and reads nothing of the
//! human's screen. Chromium pages may draw blank. `scripts/check/visual-check.sh` reads
//! the files. See `docs/visual-checks.md`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSButton, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSDictionary, NSRect};
use serde::Serialize;

/// The variable naming the folder the probe writes to.
pub const PROBE_DIR_VAR: &str = "TANDEM_PROBE_DIR";

/// How long after launch the probe waits, so layout, motion and late work settle.
const SETTLE: Duration = Duration::from_millis(2500);

/// One window, as the probe saw it.
#[derive(Debug, Serialize)]
struct WindowInfo {
    number: isize,
    class: String,
    /// The framework or app that defines the window's class.
    owner: Option<String>,
    title: String,
    frame: [f64; 4],
    visible: bool,
    key: bool,
    level: isize,
    sheet: bool,
    /// The class of the view or field editor that has the keyboard.
    first_responder: Option<String>,
    /// For a field editor, the class of the text field it edits.
    editing: Option<String>,
    /// The sheet attached to this window, by number.
    attached_sheet: Option<isize>,
    /// The PNG of its content, beside `probe.json`.
    png: Option<String>,
    views: Vec<ViewInfo>,
}

/// One view on screen, in its window's coordinates, origin at the top left.
#[derive(Debug, Serialize)]
struct ViewInfo {
    depth: usize,
    class: String,
    frame: [f64; 4],
    alpha: f64,
    /// The words it shows: a label's text or a button's title.
    text: Option<String>,
    /// For a label, the size its words need, to spot clipped text.
    needs: Option<[f64; 2]>,
}

/// Writes the probe once the app has settled, if `TANDEM_PROBE_DIR` is set.
pub fn schedule_from_env() {
    let Some(dir) = std::env::var_os(PROBE_DIR_VAR).map(PathBuf::from) else {
        return;
    };
    tracing::info!(dir = %dir.display(), "visual probe armed");
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE);
        super::main_queue::on_main(move || {
            if let Err(err) = write(&dir) {
                tracing::warn!(%err, "visual probe failed");
            }
        });
    });
}

/// Writes every window of the app to `dir`.
fn write(dir: &Path) -> std::io::Result<()> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Ok(());
    };
    std::fs::create_dir_all(dir)?;
    let app = NSApplication::sharedApplication(mtm);
    let mut windows = Vec::new();
    for window in app.windows() {
        windows.push(window_info(&window, dir));
    }
    let json = serde_json::to_vec_pretty(&windows).map_err(std::io::Error::other)?;
    std::fs::write(dir.join("probe.json"), json)?;
    tracing::info!(windows = windows.len(), "visual probe written");
    Ok(())
}

fn window_info(window: &NSWindow, dir: &Path) -> WindowInfo {
    let number = window.windowNumber();
    let visible = window.isVisible();
    let mut views = Vec::new();
    let mut png = None;
    if let Some(root) = window.contentView() {
        let height = root.bounds().size.height;
        walk(&root, &root, height, 0, &mut views);
        if visible {
            let name = format!("window-{number}.png");
            match draw(&root, &dir.join(&name)) {
                Ok(()) => png = Some(name),
                Err(err) => tracing::warn!(%err, number, "could not draw a window"),
            }
        }
    }
    let f = window.frame();
    let responder = window.firstResponder();
    let first_responder = responder
        .as_ref()
        .map(|r| r.class().name().to_string_lossy().into_owned());
    let editing = responder
        .as_ref()
        .and_then(|r| r.downcast_ref::<objc2_app_kit::NSTextView>())
        .filter(|t| t.isFieldEditor())
        .and_then(|t| t.delegate())
        .map(|d| {
            AsRef::<objc2::runtime::AnyObject>::as_ref(&*d)
                .class()
                .name()
                .to_string_lossy()
                .into_owned()
        });
    WindowInfo {
        number,
        class: window.class().name().to_string_lossy().into_owned(),
        // SAFETY: a class read from a live window is a valid class.
        owner: unsafe { objc2_foundation::NSBundle::bundleForClass(defining_class(window)) }
            .bundleIdentifier()
            .map(|id| id.to_string()),
        title: window.title().to_string(),
        frame: [f.origin.x, f.origin.y, f.size.width, f.size.height],
        visible,
        key: window.isKeyWindow(),
        level: window.level(),
        sheet: window.isSheet(),
        first_responder,
        editing,
        attached_sheet: window.attachedSheet().map(|s| s.windowNumber()),
        png,
        views,
    }
}

/// The window's own class, under the subclass key-value observing makes.
fn defining_class(window: &NSWindow) -> &'static objc2::runtime::AnyClass {
    let class = window.class();
    if class.name().to_bytes().starts_with(b"NSKVONotifying_") {
        class.superclass().unwrap_or(class)
    } else {
        class
    }
}

/// Records `view` and every visible view under it.
fn walk(view: &NSView, root: &NSView, height: f64, depth: usize, out: &mut Vec<ViewInfo>) {
    if view.isHidden() || view.alphaValue() <= 0.0 {
        return;
    }
    let r: NSRect = view.convertRect_toView(view.bounds(), Some(root));
    // The root may not be flipped. Report from the top either way.
    let y = if root.isFlipped() {
        r.origin.y
    } else {
        height - r.origin.y - r.size.height
    };
    let (text, needs) = words(view);
    out.push(ViewInfo {
        depth,
        class: view.class().name().to_string_lossy().into_owned(),
        frame: [r.origin.x, y, r.size.width, r.size.height],
        alpha: view.alphaValue(),
        text,
        needs,
    });
    for child in view.subviews() {
        walk(&child, root, height, depth + 1, out);
    }
}

/// The words a label or button shows, and for a label the size they need.
fn words(view: &NSView) -> (Option<String>, Option<[f64; 2]>) {
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        let text = field.stringValue().to_string();
        let width = view.frame().size.width;
        let need = field.cell().map(|cell| {
            let bounds = NSRect::new(
                objc2_foundation::NSPoint::new(0.0, 0.0),
                objc2_foundation::NSSize::new(width, f64::MAX),
            );
            cell.cellSizeForBounds(bounds)
        });
        return (
            Some(text).filter(|t| !t.is_empty()),
            need.map(|s| [s.width.ceil(), s.height.ceil()]),
        );
    }
    if let Some(button) = view.downcast_ref::<NSButton>() {
        let title = button.title().to_string();
        return (Some(title).filter(|t| !t.is_empty()), None);
    }
    (None, None)
}

/// Draws `view` into a PNG at `path`. AppKit marks the encoding unsafe.
#[allow(unsafe_code)]
fn draw(view: &NSView, path: &Path) -> std::io::Result<()> {
    view.layoutSubtreeIfNeeded();
    let bounds = view.bounds();
    let rep: Retained<_> = view
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .ok_or_else(|| std::io::Error::other("no bitmap"))?;
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    // SAFETY: an empty property dictionary is valid for PNG.
    let data = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .ok_or_else(|| std::io::Error::other("could not encode the PNG"))?;
    std::fs::write(path, data.to_vec())
}
