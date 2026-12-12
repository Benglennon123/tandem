//! [`DevToolsDock`]: DevTools for one tab, docked over the tab or in a window of
//! their own.
//!
//! The engine makes DevTools as Chrome's own frontend, which docks itself. Docked,
//! DevTools fill the tab's view and draw their panels, their split and the device
//! toolbar. The page sits above them where they say. In a window, the page has the
//! tab again. Moving between them moves the view, so DevTools keep their state.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly as _, Message as _};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSView, NSWindow, NSWindowOrderingMode,
    NSWindowStyleMask, NSWindowWillCloseNotification,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSOperationQueue, NSPoint, NSRect, NSSize, NSString,
};

use super::style::color;
use crate::model::devtools_dock::{self, Frame};
use crate::tokens::Color;

/// The DevTools window's size the first time it opens, in points. Later it opens
/// where the human left it.
const WINDOW_SIZE: NSSize = NSSize::new(1000.0, 720.0);

/// Where AppKit keeps the DevTools window's place between launches.
const WINDOW_AUTOSAVE: &str = "tandem.devtools";

/// Title of the DevTools window.
const WINDOW_TITLE: &str = "Developer tools";

/// The DevTools window, and the observer that hears it close.
struct ToolsWindow {
    window: Retained<NSWindow>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl ToolsWindow {
    /// Stops listening, then closes the window. Closing it this way never closes
    /// DevTools.
    fn close(self) {
        forget_observer(&self.observer);
        self.window.close();
    }
}

fn forget_observer(observer: &ProtocolObject<dyn NSObjectProtocol>) {
    let center = NSNotificationCenter::defaultCenter();
    let observer: &AnyObject = observer.as_ref();
    // SAFETY: the observer is the token `addObserverForName` returned.
    unsafe { center.removeObserver(observer) };
}

/// DevTools placed for one tab. Dropping it takes them away and gives the page
/// the whole tab again.
pub struct DevToolsDock {
    container: Retained<NSView>,
    page: Retained<NSView>,
    tools: Retained<NSView>,
    window: Rc<RefCell<Option<ToolsWindow>>>,
    docked: Cell<bool>,
    /// Where DevTools last put the page, from the tab view's top left.
    bounds: Cell<Option<Frame>>,
    on_closed: Rc<dyn Fn()>,
}

impl std::fmt::Debug for DevToolsDock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevToolsDock")
            .field("docked", &self.docked.get())
            .finish_non_exhaustive()
    }
}

impl DevToolsDock {
    /// Docks DevTools' `tools` view over `container`, the tab's view, under `page`.
    /// The page keeps the tab until DevTools say where it goes. `on_closed` hears
    /// the human close the DevTools window.
    #[must_use]
    pub fn new(
        container: &NSView,
        page: &NSView,
        tools: &NSView,
        on_closed: impl Fn() + 'static,
    ) -> Self {
        let dock = Self {
            container: container.retain(),
            page: page.retain(),
            tools: tools.retain(),
            window: Rc::new(RefCell::new(None)),
            docked: Cell::new(false),
            bounds: Cell::new(None),
            on_closed: Rc::new(on_closed),
        };
        dock.dock_in_tab();
        dock
    }

    /// Docks DevTools in the tab, or moves them to a window of their own.
    pub fn set_docked(&self, mtm: MainThreadMarker, docked: bool) {
        if docked {
            self.dock_in_tab();
        } else {
            self.open_window(mtm);
        }
    }

    /// Puts the page where docked DevTools say, measured from the tab view's top left.
    pub fn set_page_bounds(&self, x: f64, y: f64, width: f64, height: f64) {
        self.bounds.set(Some(Frame {
            x,
            y,
            width,
            height,
        }));
        if self.docked.get() {
            self.place_page();
        }
    }

    /// Brings DevTools forward: their window, when they are in one.
    pub fn bring_forward(&self) {
        if let Some(w) = self.window.borrow().as_ref() {
            w.window.makeKeyAndOrderFront(None);
        }
    }

    fn dock_in_tab(&self) {
        if let Some(w) = self.window.borrow_mut().take() {
            w.close();
        }
        self.tools.removeFromSuperview();
        self.tools.setFrame(self.container.bounds());
        self.tools.setAutoresizingMask(fill());
        self.container.addSubview_positioned_relativeTo(
            &self.tools,
            NSWindowOrderingMode::Below,
            Some(&self.page),
        );
        self.docked.set(true);
        self.place_page();
    }

    /// Puts the page where DevTools last said, or over the whole tab until they do.
    fn place_page(&self) {
        let size = self.container.bounds().size;
        let frame = self.bounds.get().map_or(
            Frame {
                x: 0.0,
                y: 0.0,
                width: size.width,
                height: size.height,
            },
            |b| devtools_dock::page_frame(b, size.width, size.height),
        );
        let y = if self.container.isFlipped() {
            size.height - frame.y - frame.height
        } else {
            frame.y
        };
        self.page.setFrame(NSRect::new(
            NSPoint::new(frame.x, y),
            NSSize::new(frame.width, frame.height),
        ));
        // Near enough as the tab resizes, until DevTools send the page's new place.
        self.page.setAutoresizingMask(fill());
    }

    fn fill_with_page(&self) {
        self.page.setFrame(self.container.bounds());
        self.page.setAutoresizingMask(fill());
    }

    /// Puts DevTools in a window of their own, made the first time.
    fn open_window(&self, mtm: MainThreadMarker) {
        self.docked.set(false);
        self.fill_with_page();
        if let Some(w) = self.window.borrow().as_ref() {
            w.window.makeKeyAndOrderFront(None);
            return;
        }
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), WINDOW_SIZE);
        // SAFETY: a plain window from AppKit's designated initializer.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: we keep our own strong reference, so AppKit must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(WINDOW_TITLE));
        window.setBackgroundColor(Some(&color(Color::Paper)));
        window.setMinSize(NSSize::new(
            devtools_dock::MIN_WINDOW,
            devtools_dock::MIN_WINDOW,
        ));
        if !window.setFrameUsingName(&NSString::from_str(WINDOW_AUTOSAVE)) {
            window.center();
        }
        window.setFrameAutosaveName(&NSString::from_str(WINDOW_AUTOSAVE));
        self.tools.removeFromSuperview();
        self.tools.setAutoresizingMask(fill());
        if let Some(content) = window.contentView() {
            self.tools.setFrame(content.bounds());
            content.addSubview(&self.tools);
        }
        let observer = watch_close(&window, &self.window, &self.on_closed);
        window.makeKeyAndOrderFront(None);
        *self.window.borrow_mut() = Some(ToolsWindow { window, observer });
    }
}

impl Drop for DevToolsDock {
    fn drop(&mut self) {
        if let Some(w) = self.window.borrow_mut().take() {
            w.close();
        }
        self.tools.removeFromSuperview();
        self.fill_with_page();
    }
}

fn fill() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}

/// Calls `on_closed` when the human closes the DevTools window.
fn watch_close(
    window: &NSWindow,
    slot: &Rc<RefCell<Option<ToolsWindow>>>,
    on_closed: &Rc<dyn Fn()>,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let slot = Rc::downgrade(slot);
    let on_closed = Rc::downgrade(on_closed);
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        // The window is closing itself: forget it without closing it again.
        let taken = slot.upgrade().and_then(|s| s.borrow_mut().take());
        if let Some(w) = taken {
            forget_observer(&w.observer);
        }
        if let Some(on_closed) = on_closed.upgrade() {
            on_closed();
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    let object: &AnyObject = window.as_ref();
    // SAFETY: the object is the window the notification names, and the main queue
    // runs the block on the main thread, where the dock lives.
    unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWindowWillCloseNotification),
            Some(object),
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    }
}
