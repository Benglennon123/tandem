//! Page tools for embedded browsers: zoom, print, save as PDF and DevTools.
//! macOS only, on the CEF UI thread.
//!
//! Get a [`PageTools`] from [`crate::embed::LiveBrowser::tools`]. It is a
//! cheap handle to the same browser, so the app can keep one per tab. DevTools
//! themselves are in [`crate::docked_devtools`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use cef::*;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSModalResponseOK, NSSavePanel, NSView};
use objc2_foundation::NSString;

pub use crate::device_emulation::{EmulatedAgent, Emulation};
use crate::docked_devtools::{self, Panel};
pub use crate::docked_devtools::{DevToolsEvent, set_dev_tools_listener};
use crate::embed::devtools;
use crate::{browsers, device_emulation, embed, file_name};

thread_local! {
    /// The device each page is shown as, by browser ID, so it can be put back after
    /// DevTools clear emulation as they go.
    static EMULATING: RefCell<HashMap<i32, Emulation>> = RefCell::new(HashMap::new());
}

/// Shows the page as its device again, if it has one. For the DevTools bridge,
/// whose cleanup clears emulation.
pub(crate) fn reapply_emulation(browser: i32) {
    let Some(emulation) = EMULATING.with(|e| e.borrow().get(&browser).copied()) else {
        return;
    };
    if let Some(host) = browsers::by_id(browser).and_then(|b| b.host()) {
        send_emulation(&host, Some(&emulation));
    }
}

/// The page closed: forget its device.
pub(crate) fn forget_emulation(browser: i32) {
    EMULATING.with(|e| e.borrow_mut().remove(&browser));
}

fn send_emulation(host: &BrowserHost, emulation: Option<&Emulation>) {
    for (method, params) in device_emulation::calls(emulation) {
        devtools::send_once(host, method, params);
    }
}

/// Chromium zoom levels are powers of 1.2: level 1 is 120 percent.
const ZOOM_BASE: f64 = 1.2;

/// The Chromium zoom level for a percent.
fn level_for(percent: u32) -> f64 {
    (f64::from(percent.max(1)) / 100.0).ln() / ZOOM_BASE.ln()
}

/// The percent for a Chromium zoom level, rounded to a whole percent.
fn percent_for(level: f64) -> u32 {
    let percent = (100.0 * ZOOM_BASE.powf(level)).round();
    // Zoom stays within 25 to 500 percent, far inside u32.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = percent.max(1.0) as u32;
    percent
}

/// Zoom, print and DevTools for one embedded browser.
#[derive(Clone)]
pub struct PageTools {
    browser: Browser,
}

impl std::fmt::Debug for PageTools {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageTools")
            .field("id", &self.browser.identifier())
            .finish()
    }
}

impl PageTools {
    pub(crate) fn new(browser: Browser) -> Self {
        Self { browser }
    }

    /// The page's browser ID, as [`DevToolsEvent`]s name it.
    #[must_use]
    pub fn id(&self) -> i32 {
        self.browser.identifier()
    }

    /// The page's own view. `None` once closed.
    #[must_use]
    pub fn page_view(&self) -> Option<Retained<NSView>> {
        embed::LiveBrowser {
            browser: self.browser.clone(),
        }
        .view()
    }

    /// The main frame's URL. Empty before anything loads.
    #[must_use]
    pub fn url(&self) -> String {
        self.browser
            .main_frame()
            .map(|f| CefString::from(&f.url()).to_string())
            .unwrap_or_default()
    }

    /// The page's zoom, in percent.
    #[must_use]
    pub fn zoom_percent(&self) -> u32 {
        self.browser
            .host()
            .map_or(100, |h| percent_for(h.zoom_level()))
    }

    /// Sets the page's zoom, in percent.
    pub fn set_zoom_percent(&self, percent: u32) {
        if let Some(host) = self.browser.host() {
            host.set_zoom_level(level_for(percent));
        }
    }

    /// Prints the page with the native macOS print dialog.
    pub fn print(&self) {
        if let Some(host) = self.browser.host() {
            host.print();
        }
    }

    /// Asks where to save, then writes the page there as a PDF.
    pub fn save_pdf(&self) {
        let Some(host) = self.browser.host() else {
            return;
        };
        let Some(path) = choose_save_path(&file_name::pdf_name(&self.url())) else {
            return;
        };
        let path = path.to_string_lossy().into_owned();
        let settings = PdfPrintSettings {
            print_background: 1,
            ..Default::default()
        };
        let mut callback = PdfDone::new();
        host.print_to_pdf(
            Some(&CefString::from(path.as_str())),
            Some(&settings),
            Some(&mut callback),
        );
    }

    /// Whether DevTools are open for this page.
    #[must_use]
    pub fn has_dev_tools(&self) -> bool {
        docked_devtools::is_open(self.id())
    }

    /// Opens DevTools, or brings them forward. The app hears
    /// [`DevToolsEvent::Opened`] and places them.
    pub fn show_dev_tools(&self) {
        docked_devtools::open(&self.browser, Panel::Last);
    }

    /// Opens DevTools if they are closed, and closes them if they are open.
    pub fn toggle_dev_tools(&self) {
        if self.has_dev_tools() {
            self.close_dev_tools();
        } else {
            self.show_dev_tools();
        }
    }

    /// Closes this page's DevTools, if open. The app hears [`DevToolsEvent::Closed`].
    pub fn close_dev_tools(&self) {
        docked_devtools::close(self.id());
    }

    /// Opens DevTools on its console panel.
    pub fn show_console(&self) {
        docked_devtools::open(&self.browser, Panel::Console);
    }

    /// Shows the page as `emulation`, or as itself again for `None`. Repeating the
    /// same one sends nothing.
    pub fn emulate(&self, emulation: Option<Emulation>) {
        let id = self.id();
        let same = EMULATING.with(|e| e.borrow().get(&id).copied() == emulation);
        if same {
            return;
        }
        EMULATING.with(|e| match emulation {
            Some(em) => e.borrow_mut().insert(id, em),
            None => e.borrow_mut().remove(&id),
        });
        if let Some(host) = self.browser.host() {
            send_emulation(&host, emulation.as_ref());
        }
        tracing::debug!(browser = id, on = emulation.is_some(), "device emulation");
    }

    /// Opens DevTools on the element at a point in the page's view.
    pub fn inspect_element(&self, x: i32, y: i32) {
        docked_devtools::open(&self.browser, Panel::Element(x, y));
    }
}

/// Shows the save panel with a suggested name. `None` if cancelled.
pub(crate) fn choose_save_path(suggested: &str) -> Option<PathBuf> {
    let mtm = MainThreadMarker::new()?;
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(suggested));
    panel.setCanCreateDirectories(true);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let path = panel.URL()?.path()?;
    Some(PathBuf::from(path.to_string()))
}

wrap_pdf_print_callback! {
    struct PdfDone;

    impl PdfPrintCallback {
        fn on_pdf_print_finished(&self, path: Option<&CefString>, ok: i32) {
            let path = path.map(CefString::to_string).unwrap_or_default();
            if ok != 0 {
                tracing::info!(%path, "saved page as pdf");
            } else {
                tracing::warn!(%path, "could not save page as pdf");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_levels_round_trip() {
        assert!(level_for(100).abs() < 1e-9);
        assert!((level_for(120) - 1.0).abs() < 1e-9);
        for percent in [
            25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300,
        ] {
            assert_eq!(percent_for(level_for(percent)), percent);
        }
    }
}
