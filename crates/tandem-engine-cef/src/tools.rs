//! Page tools for embedded browsers: zoom, print, save as PDF and DevTools.
//! macOS only, on the CEF UI thread.
//!
//! Get a [`PageTools`] from [`crate::embed::LiveBrowser::tools`]. It is a
//! cheap handle to the same browser, so the app can keep one per tab.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use cef::*;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
use objc2_foundation::NSString;

use crate::{browsers, embed, file_name};

/// Chromium zoom levels are powers of 1.2: level 1 is 120 percent.
const ZOOM_BASE: f64 = 1.2;

/// Runs in the DevTools window to show its console panel.
const SHOW_CONSOLE: &str = "DevToolsAPI.showPanel('console')";

thread_local! {
    /// Open DevTools browsers, by the identifier of the browser they inspect.
    static DEVTOOLS: RefCell<HashMap<i32, Browser>> = RefCell::new(HashMap::new());
}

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

    /// Opens DevTools in its own window, or brings it forward.
    pub fn show_dev_tools(&self) {
        self.open_dev_tools(false, None);
    }

    /// Opens DevTools if they are closed, and closes them if they are open, as
    /// F12 does in Chrome.
    pub fn toggle_dev_tools(&self) {
        let open = DEVTOOLS.with(|d| d.borrow().contains_key(&self.browser.identifier()));
        match (open, self.browser.host()) {
            (true, Some(host)) => {
                host.close_dev_tools();
                tracing::info!(browser = self.browser.identifier(), "devtools closed");
            }
            _ => self.show_dev_tools(),
        }
    }

    /// Opens DevTools on its console panel.
    pub fn show_console(&self) {
        self.open_dev_tools(true, None);
    }

    /// Opens DevTools on the element at a point in the page's view.
    pub fn inspect_element(&self, x: i32, y: i32) {
        self.open_dev_tools(false, Some(Point { x, y }));
    }

    fn open_dev_tools(&self, console: bool, at: Option<Point>) {
        let Some(host) = self.browser.host() else {
            return;
        };
        let inspected = self.browser.identifier();
        let open = DEVTOOLS.with(|d| d.borrow().get(&inspected).cloned());
        // CEF always makes DevTools as Chrome's own DevTools window, which refuses
        // Alloy style and a parent view on macOS. Chrome sizes and places it,
        // where the human last left it, so no bounds are passed.
        let info = WindowInfo {
            runtime_style: RuntimeStyle::CHROME,
            ..Default::default()
        };
        // A new window shows the console once its frontend loads. An open one
        // is only brought forward, so switch its panel now.
        let mut client = DevToolsClient::new(inspected, console && open.is_none());
        host.show_dev_tools(
            Some(&info),
            Some(&mut client),
            Some(&BrowserSettings::default()),
            at.as_ref(),
        );
        if let (true, Some(devtools)) = (console, open) {
            show_console_in(&devtools);
        }
        tracing::info!(browser = inspected, console, "devtools shown");
    }
}

/// Runs the console switch in a DevTools window.
fn show_console_in(devtools: &Browser) {
    if let Some(frame) = devtools.main_frame() {
        frame.execute_java_script(Some(&CefString::from(SHOW_CONSOLE)), None, 0);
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

wrap_client! {
    struct DevToolsClient {
        inspected: i32,
        console: bool,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(DevToolsLifeSpan::new(self.inspected))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(DevToolsLoad::new(self.console))
        }
    }
}

wrap_load_handler! {
    struct DevToolsLoad {
        console: bool,
    }

    impl LoadHandler {
        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: i32,
        ) {
            let main = frame.is_some_and(|f| f.is_main() != 0);
            if let (true, true, Some(browser)) = (self.console, main, browser) {
                show_console_in(browser);
            }
        }
    }
}

wrap_life_span_handler! {
    struct DevToolsLifeSpan {
        inspected: i32,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                DEVTOOLS.with(|d| d.borrow_mut().insert(self.inspected, browser.clone()));
                // Registered so quitting waits for this window to close too.
                browsers::register_browser(browser.clone());
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                DEVTOOLS.with(|d| d.borrow_mut().remove(&self.inspected));
                browsers::unregister_browser(browser.identifier(), embed::is_quitting());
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
