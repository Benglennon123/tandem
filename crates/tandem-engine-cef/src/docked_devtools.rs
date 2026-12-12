//! DevTools that dock beside their page. macOS only, on the CEF UI thread.
//!
//! CEF can only open DevTools as Chrome's own window, which refuses to sit inside
//! another view on macOS. So tandem opens Chromium's DevTools page itself, in a
//! browser of its own inside a view that belongs to no window yet, connects it to
//! the page through [`crate::devtools_bridge`], and is its embedder, as Chrome is
//! (see [`crate::devtools_host`]). The frontend then docks itself, draws its own
//! split, dock menu and device toolbar, and says where the page goes.
//!
//! The app hears [`DevToolsEvent::Opened`] and puts that view over the whole tab,
//! with the page above it where [`DevToolsEvent::PageBounds`] says, or in a window
//! for [`DevToolsEvent::Docked`] false. Closing takes the browser's view out, as CEF
//! needs to finish closing a browser it did not make a window for. See ADR 0080.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use cef::*;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::devtools_embedder::Action;
pub use crate::devtools_embedder::PageBounds;
use crate::{browsers, devtools_bridge, devtools_host, embed};

/// The size of the view DevTools are made in, in points, until the app places it.
const SIZE: (i32, i32) = (800, 600);

/// The only pages the DevTools browser may show.
const FRONTEND_SCHEME: &str = "devtools://";

/// Shows the console in DevTools that are already open, as their `panel=console`
/// address does for new ones.
const SHOW_CONSOLE: &str = "import('devtools://devtools/bundled/ui/legacy/legacy.js').then((ui) => ui.ViewManager.ViewManager.instance().showView('console'))";

/// What happened to a page's DevTools, for the app to place or take away.
#[derive(Debug)]
pub enum DevToolsEvent {
    /// DevTools opened, or were asked for again while open, for the page whose
    /// browser has this ID. `view` holds them. Put it on screen, or bring it forward.
    Opened {
        /// The ID of the browser they inspect. See [`crate::tools::PageTools::id`].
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
    /// Docked DevTools put the page here, in the DevTools view's points from its top
    /// left: beside their own panels, or inside the device toolbar's frame.
    PageBounds {
        /// The ID of the browser they inspect.
        inspected: i32,
        /// Where the page goes.
        bounds: PageBounds,
    },
    /// DevTools docked beside the page, or went to a window of their own.
    Docked {
        /// The ID of the browser they inspect.
        inspected: i32,
        /// True to dock, false for a window.
        docked: bool,
    },
    /// DevTools asked to open a web address in a new tab, such as a link to docs.
    OpenUrl {
        /// The ID of the browser they inspect.
        inspected: i32,
        /// The address, `http` or `https` only.
        url: String,
    },
}

/// Where DevTools open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Panel {
    /// Where the human left them.
    Last,
    /// On the console.
    Console,
    /// On the element at a point in the page's view, in CSS pixels.
    Element(i32, i32),
}

/// One page's DevTools.
struct Open {
    /// Which frontend this is, so a closing one never forgets the one opened after it.
    frontend: u64,
    /// The view the DevTools browser fills.
    host: Retained<NSView>,
    /// The DevTools browser, once CEF made it.
    browser: Option<Browser>,
    /// Closed before the browser arrived: close it as it does.
    closing: bool,
}

type Listener = Rc<dyn Fn(DevToolsEvent)>;

thread_local! {
    /// Open DevTools, by the ID of the browser they inspect.
    static OPEN: RefCell<HashMap<i32, Open>> = RefCell::new(HashMap::new());
    /// The number the next frontend gets.
    static NEXT_FRONTEND: Cell<u64> = const { Cell::new(0) };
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

/// Whether DevTools are open for the page.
pub(crate) fn is_open(inspected: i32) -> bool {
    OPEN.with(|o| o.borrow().contains_key(&inspected))
}

/// Opens DevTools for `page` on `panel`, or brings open ones forward.
pub(crate) fn open(page: &Browser, panel: Panel) {
    let inspected = page.identifier();
    let open = OPEN.with(|o| {
        let all = o.borrow();
        let open = all.get(&inspected)?;
        Some((open.host.clone(), open.browser.clone()))
    });
    if let Some((view, browser)) = open {
        match panel {
            Panel::Element(x, y) => devtools_bridge::inspect(inspected, x, y),
            Panel::Console => {
                if let Some(frame) = browser.and_then(|b| b.main_frame()) {
                    frame.execute_java_script(Some(&CefString::from(SHOW_CONSOLE)), None, 0);
                }
            }
            Panel::Last => {}
        }
        emit(DevToolsEvent::Opened { inspected, view });
        return;
    }
    let (Some(mtm), Some(host)) = (MainThreadMarker::new(), page.host()) else {
        return;
    };
    let Some(url) = devtools_bridge::frontend_url(inspected, panel == Panel::Console) else {
        return;
    };
    if let Panel::Element(x, y) = panel {
        devtools_bridge::inspect(inspected, x, y);
    }
    let view = new_host(mtm);
    let (width, height) = SIZE;
    let bounds = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let view_ptr: *const NSView = &*view;
    let info = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        ..Default::default()
    }
    .set_as_child(view_ptr.cast_mut().cast(), &bounds);
    let frontend = NEXT_FRONTEND.with(|n| n.replace(n.get() + 1));
    let mut client = FrontendClient::new(inspected, frontend);
    // The page's own profile, so a private window's DevTools keep nothing.
    let mut context = host.request_context();
    let mut extra = None;
    devtools_host::add_extra_info(&mut extra);
    let started = browser_host_create_browser(
        Some(&info),
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&BrowserSettings::default()),
        extra.as_mut(),
        context.as_mut(),
    );
    if started == 0 {
        devtools_bridge::close(inspected);
        tracing::warn!(browser = inspected, "devtools could not open");
        return;
    }
    OPEN.with(|o| {
        o.borrow_mut().insert(
            inspected,
            Open {
                frontend,
                host: view.clone(),
                browser: None,
                closing: false,
            },
        );
    });
    emit(DevToolsEvent::Opened { inspected, view });
    tracing::info!(browser = inspected, ?panel, "devtools opened");
}

/// Closes the page's DevTools, if open. The app hears [`DevToolsEvent::Closed`].
pub(crate) fn close(inspected: i32) {
    let browser = OPEN.with(|o| {
        let mut all = o.borrow_mut();
        let open = all.get_mut(&inspected)?;
        open.closing = true;
        open.browser.clone()
    });
    if let Some(host) = browser.and_then(|b| b.host()) {
        host.close_browser(1);
    }
}

/// Does what the frontend asked of its embedder. UI thread only.
pub(crate) fn embedder_action(inspected: i32, action: Action) {
    match action {
        Action::Close => close(inspected),
        Action::Front => {
            if let Some(view) = OPEN.with(|o| o.borrow().get(&inspected).map(|o| o.host.clone())) {
                emit(DevToolsEvent::Opened { inspected, view });
            }
        }
        Action::Bounds(bounds) => emit(DevToolsEvent::PageBounds { inspected, bounds }),
        Action::Docked(docked) => emit(DevToolsEvent::Docked { inspected, docked }),
        Action::Open(url) => emit(DevToolsEvent::OpenUrl { inspected, url }),
    }
}

/// The inspected page closed, so its DevTools go too.
pub(crate) fn page_closed(inspected: i32) {
    close(inspected);
}

/// An empty view for DevTools to fill, in no window yet.
fn new_host(mtm: MainThreadMarker) -> Retained<NSView> {
    let (width, height) = SIZE;
    let frame = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(f64::from(width), f64::from(height)),
    );
    let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
    view.setAutoresizesSubviews(true);
    view
}

/// The DevTools browser's own view. `None` once closed.
fn browser_view(browser: &Browser) -> Option<Retained<NSView>> {
    embed::LiveBrowser {
        browser: browser.clone(),
    }
    .view()
}

/// The page's DevTools are going. Tells the app once. Only `frontend`'s own entry
/// goes, never one opened for the page while it closed.
fn forget(inspected: i32, frontend: u64) {
    let gone = OPEN.with(|o| {
        let mut all = o.borrow_mut();
        let ours = all
            .get(&inspected)
            .is_some_and(|open| open.frontend == frontend);
        ours.then(|| all.remove(&inspected)).flatten()
    });
    if gone.is_some() {
        devtools_bridge::close(inspected);
        emit(DevToolsEvent::Closed { inspected });
        tracing::info!(browser = inspected, "devtools closed");
    }
}

wrap_client! {
    struct FrontendClient {
        inspected: i32,
        frontend: u64,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(FrontendLifeSpan::new(self.inspected, self.frontend))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(FrontendRequests::new())
        }
    }
}

wrap_request_handler! {
    struct FrontendRequests;

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // DevTools stay DevTools: nothing in them may load another page there.
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            i32::from(!url.starts_with(FRONTEND_SCHEME))
        }
    }
}

wrap_life_span_handler! {
    struct FrontendLifeSpan {
        inspected: i32,
        frontend: u64,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            _target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // DevTools open no windows of their own.
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            // Registered so quitting waits for DevTools to close too.
            browsers::register_browser(browser.clone());
            let closing = OPEN.with(|o| {
                let mut all = o.borrow_mut();
                let open = all.get_mut(&self.inspected)?;
                if open.frontend != self.frontend {
                    return None;
                }
                open.browser = Some(browser.clone());
                Some(open.closing)
            });
            if closing != Some(false) {
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
                return;
            }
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
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            // Returning 0 makes CEF close the window the view is in, which may be
            // the whole chrome. CEF finishes closing once the view is freed instead.
            if let Some(view) = browser.and_then(|b| browser_view(b)) {
                view.removeFromSuperview();
            }
            forget(self.inspected, self.frontend);
            1
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            forget(self.inspected, self.frontend);
            if let Some(browser) = browser {
                browsers::unregister_browser(browser.identifier(), embed::is_quitting());
            }
        }
    }
}
