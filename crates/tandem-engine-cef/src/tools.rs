//! Page tools for embedded browsers: zoom, print, save as PDF and DevTools.
//! macOS only, on the CEF UI thread.
//!
//! Get a [`PageTools`] from [`crate::embed::LiveBrowser::tools`]. It is a
//! cheap handle to the same browser, so the app can keep one per tab.
//!
//! DevTools are made inside a view of their own that belongs to no window yet.
//! The app hears [`DevToolsEvent::Opened`] and puts that view beside the page or in
//! a window, and moves it as the human likes. Closing takes the browser's view out
//! of it, as CEF needs to finish closing a browser it did not make a window for.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use cef::*;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSModalResponseOK, NSSavePanel, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::{browsers, embed, file_name};

/// Chromium zoom levels are powers of 1.2: level 1 is 120 percent.
const ZOOM_BASE: f64 = 1.2;

/// The size of the view DevTools are made in, in points, until the app places it.
const DEVTOOLS_SIZE: (i32, i32) = (800, 600);

/// Runs in the DevTools frontend to show its console panel.
const SHOW_CONSOLE: &str = "DevToolsAPI.showPanel('console')";

/// What happened to a page's DevTools, for the app to place or take away.
#[derive(Debug)]
pub enum DevToolsEvent {
    /// DevTools opened, or were asked for again while open, for the page whose
    /// browser has this ID. `view` holds them. Put it on screen, or bring it forward.
    Opened {
        /// The ID of the browser they inspect. See [`PageTools::id`].
        inspected: i32,
        /// The view DevTools fill. It follows its own size.
        view: Retained<NSView>,
    },
    /// The page's DevTools closed, because the human closed them or the page went.
    /// Take their view off screen.
    Closed {
        /// The ID of the browser they inspected.
        inspected: i32,
    },
}

/// One page's DevTools.
struct Open {
    /// The view the DevTools browser fills.
    host: Retained<NSView>,
    /// The DevTools browser, once CEF made it.
    browser: Option<Browser>,
}

type Listener = Rc<dyn Fn(DevToolsEvent)>;

thread_local! {
    /// Open DevTools, by the identifier of the browser they inspect.
    static DEVTOOLS: RefCell<HashMap<i32, Open>> = RefCell::new(HashMap::new());
    /// Hears [`DevToolsEvent`]s. Set once by the app.
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
    /// Events waiting for the next turn of the UI loop.
    static PENDING: RefCell<Vec<DevToolsEvent>> = const { RefCell::new(Vec::new()) };
}

/// Sets what hears DevTools open and close. UI thread only.
pub fn set_dev_tools_listener(listener: impl Fn(DevToolsEvent) + 'static) {
    LISTENER.with(|l| *l.borrow_mut() = Some(Rc::new(listener)));
}

/// Tells the app on the next turn of the UI loop, never from inside a CEF call or
/// the app's own call into here.
fn emit(event: DevToolsEvent) {
    let first = PENDING.with(|p| {
        let mut pending = p.borrow_mut();
        pending.push(event);
        pending.len() == 1
    });
    if first {
        embed::post_to_ui(deliver);
    }
}

fn deliver() {
    let events = PENDING.with(RefCell::take);
    let Some(listener) = LISTENER.with(|l| l.borrow().clone()) else {
        return;
    };
    for event in events {
        listener(event);
    }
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
        DEVTOOLS.with(|d| d.borrow().contains_key(&self.id()))
    }

    /// Opens DevTools, or brings them forward. The app hears
    /// [`DevToolsEvent::Opened`] and places them.
    pub fn show_dev_tools(&self) {
        self.open_dev_tools(false, None);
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
        if let Some(host) = self.browser.host() {
            host.close_dev_tools();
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
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let inspected = self.id();
        let (view, open) = DEVTOOLS.with(|d| {
            let mut all = d.borrow_mut();
            let open = all.get(&inspected).and_then(|o| o.browser.clone());
            let entry = all.entry(inspected).or_insert_with(|| Open {
                host: new_host(mtm),
                browser: None,
            });
            (entry.host.clone(), open)
        });
        let size = view.bounds().size;
        let bounds = Rect {
            x: 0,
            y: 0,
            width: to_px(size.width),
            height: to_px(size.height),
        };
        let view_ptr: *const NSView = &*view;
        let info = WindowInfo {
            runtime_style: RuntimeStyle::ALLOY,
            ..Default::default()
        }
        .set_as_child(view_ptr.cast_mut().cast(), &bounds);
        // New DevTools show the console once their frontend loads. Open ones are
        // only brought forward, so switch their panel now.
        let mut client = DevToolsClient::new(inspected, console && open.is_none());
        host.show_dev_tools(
            Some(&info),
            Some(&mut client),
            Some(&BrowserSettings::default()),
            at.as_ref(),
        );
        if let (true, Some(devtools)) = (console, &open) {
            show_console_in(devtools);
        }
        emit(DevToolsEvent::Opened { inspected, view });
        tracing::info!(browser = inspected, console, "devtools shown");
    }
}

/// An empty view for DevTools to fill, in no window yet.
fn new_host(mtm: MainThreadMarker) -> Retained<NSView> {
    let (width, height) = DEVTOOLS_SIZE;
    let frame = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(f64::from(width), f64::from(height)),
    );
    let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
    view.setAutoresizesSubviews(true);
    view
}

/// Points to whole pixels for CEF's bounds, which are only a first guess here.
fn to_px(points: f64) -> i32 {
    // View sizes are small and positive, far inside i32.
    #[allow(clippy::cast_possible_truncation)]
    let px = points.round() as i32;
    px.max(1)
}

/// The DevTools browser's own view. `None` once closed.
fn browser_view(browser: &Browser) -> Option<Retained<NSView>> {
    embed::LiveBrowser {
        browser: browser.clone(),
    }
    .view()
}

/// Runs the console switch in a DevTools frontend.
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
            let Some(browser) = browser else { return };
            DEVTOOLS.with(|d| {
                if let Some(open) = d.borrow_mut().get_mut(&self.inspected) {
                    open.browser = Some(browser.clone());
                }
            });
            // Fill the host and follow it, as it was sized before the app placed it.
            if let Some(view) = browser_view(browser)
                // SAFETY: reads the view's superview on the main thread.
                && let Some(parent) = unsafe { view.superview() }
            {
                view.setFrame(parent.bounds());
                view.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewHeightSizable,
                );
                if let Some(host) = browser.host() {
                    host.was_resized();
                }
            }
            // Registered so quitting waits for DevTools to close too.
            browsers::register_browser(browser.clone());
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            // Returning 0 makes CEF close the window the view is in, which may be
            // the whole chrome. CEF finishes closing once the view is freed instead.
            if let Some(view) = browser.and_then(|b| browser_view(b)) {
                view.removeFromSuperview();
            }
            forget(self.inspected);
            1
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            forget(self.inspected);
            if let Some(browser) = browser {
                browsers::unregister_browser(browser.identifier(), embed::is_quitting());
            }
        }
    }
}

/// The page's DevTools are going. Tells the app once.
fn forget(inspected: i32) {
    if DEVTOOLS
        .with(|d| d.borrow_mut().remove(&inspected))
        .is_some()
    {
        emit(DevToolsEvent::Closed { inspected });
        tracing::info!(browser = inspected, "devtools closed");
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
