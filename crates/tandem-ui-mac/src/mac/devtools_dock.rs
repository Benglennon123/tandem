//! [`DevToolsDock`]: developer tools beside a tab's page, docked in the tab's view
//! with a rule the human drags, or in a window of their own.
//!
//! The engine makes the tools' view. This only places it. Moving between sides
//! moves the view, so the tools keep their state. The layout itself is plain data
//! in [`crate::model::devtools_dock`].

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly as _, Message as _};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSEvent, NSView, NSWindow, NSWindowOrderingMode,
    NSWindowStyleMask, NSWindowWillCloseNotification,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSOperationQueue, NSPoint, NSRect, NSSize, NSString,
};

use super::cursor::{Cursor, set_cursor};
use super::style::color;
use super::views::{EventView, Fill, Pointer, Source, Surface, ViewEvent};
use crate::model::devtools_dock::{self, DockSide, Frame};
use crate::tokens::Color;

/// The tools window's size the first time it opens, in points. Later it opens
/// where the human left it.
const WINDOW_SIZE: NSSize = NSSize::new(1000.0, 720.0);

/// Where AppKit keeps the tools window's place between launches.
const WINDOW_AUTOSAVE: &str = "tandem.devtools";

/// Title of the tools window.
const WINDOW_TITLE: &str = "Developer tools";

/// Called when the side or docked size changes, to save it.
type OnChange = Box<dyn Fn(DockSide, f64)>;

/// The tools window, and the observer that hears it close.
struct ToolsWindow {
    window: Retained<NSWindow>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl ToolsWindow {
    /// Stops listening, then closes the window. Closing it this way never closes
    /// the tools.
    fn close(self) {
        let center = NSNotificationCenter::defaultCenter();
        let observer: &AnyObject = self.observer.as_ref();
        // SAFETY: the observer is the token `addObserverForName` returned.
        unsafe { center.removeObserver(observer) };
        self.window.close();
    }
}

struct Inner {
    /// A weak handle to this, for the handlers it hands out.
    me: Weak<Inner>,
    container: Retained<NSView>,
    page: Retained<NSView>,
    tools: Retained<NSView>,
    /// Under everything, filling the tab's view, to hear it resize.
    watch: Retained<EventView>,
    rule: Retained<Surface>,
    grip: Retained<EventView>,
    window: RefCell<Option<ToolsWindow>>,
    side: Cell<DockSide>,
    /// The docked size for the current side, as asked for. The layout clamps it.
    size: Cell<f64>,
    /// Where a drag of the rule started, in screen points, and the size then.
    drag: Cell<Option<(NSPoint, f64)>>,
    on_change: OnChange,
    /// The human closed the tools window.
    on_closed: Box<dyn Fn()>,
    removed: Cell<bool>,
}

/// Developer tools placed beside one tab's page. Dropping it takes them out.
pub struct DevToolsDock {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for DevToolsDock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevToolsDock")
            .field("side", &self.inner.side.get())
            .finish_non_exhaustive()
    }
}

impl DevToolsDock {
    /// Places `tools` on `side` of `page`, which fills `container`, the tab's view.
    /// `size` is the docked width or height. `on_change` hears the human move or
    /// resize them. `on_closed` hears them close the tools window.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mtm: MainThreadMarker,
        container: &NSView,
        page: &NSView,
        tools: &NSView,
        side: DockSide,
        size: f64,
        on_change: impl Fn(DockSide, f64) + 'static,
        on_closed: impl Fn() + 'static,
    ) -> Self {
        let watch = EventView::new(mtm, Source::DevTools, false, true);
        let rule = Surface::decoration(mtm, Fill::Separator, 0.0);
        let grip = EventView::new(mtm, Source::DevTools, true, false);
        grip.track_pointer();
        let inner = Rc::new_cyclic(|me| Inner {
            me: me.clone(),
            container: container.retain(),
            page: page.retain(),
            tools: tools.retain(),
            watch,
            rule,
            grip,
            window: RefCell::new(None),
            side: Cell::new(side),
            size: Cell::new(size),
            drag: Cell::new(None),
            on_change: Box::new(on_change),
            on_closed: Box::new(on_closed),
            removed: Cell::new(false),
        });
        let weak = inner.me.clone();
        inner.watch.set_handler(Box::new(move |_, event| {
            if let (ViewEvent::Resized, Some(inner)) = (event, weak.upgrade()) {
                inner.lay_out();
            }
            false
        }));
        let weak = inner.me.clone();
        inner
            .grip
            .set_handler(Box::new(move |_, event| grip_event(&weak, event)));
        inner.watch.setFrame(container.bounds());
        inner.watch.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        container.addSubview_positioned_relativeTo(&inner.watch, NSWindowOrderingMode::Below, None);
        inner.place(mtm);
        Self { inner }
    }

    /// Where the tools sit now.
    #[must_use]
    pub fn side(&self) -> DockSide {
        self.inner.side.get()
    }

    /// Moves the tools to `side`, docked at `size`.
    pub fn set_side(&self, side: DockSide, size: f64) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if self.inner.removed.get() {
            return;
        }
        self.inner.side.set(side);
        self.inner.size.set(size);
        self.inner.place(mtm);
    }

    /// Brings the tools window forward, when the tools are in one.
    pub fn bring_forward(&self) {
        if let Some(w) = self.inner.window.borrow().as_ref() {
            w.window.makeKeyAndOrderFront(None);
        }
    }

    /// Takes the tools out and gives the page the whole tab again. Safe to call
    /// more than once.
    pub fn remove(&self) {
        self.inner.remove();
    }
}

impl Drop for DevToolsDock {
    fn drop(&mut self) {
        self.inner.remove();
    }
}

impl Inner {
    /// Puts the tools where the current side says: docked in the tab's view, or in
    /// the tools window.
    fn place(&self, mtm: MainThreadMarker) {
        if self.side.get() == DockSide::Window {
            self.rule.removeFromSuperview();
            self.grip.removeFromSuperview();
            self.fill_with_page();
            self.open_window(mtm);
            return;
        }
        if let Some(w) = self.window.borrow_mut().take() {
            self.tools.removeFromSuperview();
            w.close();
        }
        let ordered = [
            (&*self.tools, &*self.page),
            (&**self.rule, &*self.tools),
            (&**self.grip, &**self.rule),
        ];
        for (view, above) in ordered {
            // SAFETY: reads the view's superview on the main thread.
            let parent = unsafe { view.superview() };
            if parent.as_deref() != Some(&*self.container) {
                view.removeFromSuperview();
                self.container.addSubview_positioned_relativeTo(
                    view,
                    NSWindowOrderingMode::Above,
                    Some(above),
                );
            }
        }
        // Keep the grip on top of anything laid over the page since.
        self.container.addSubview(&self.grip);
        self.lay_out();
    }

    /// Lays out the docked page and tools for the tab view's current size.
    fn lay_out(&self) {
        let bounds = self.container.bounds().size;
        let side = self.side.get();
        let Some(layout) =
            devtools_dock::layout(bounds.width, bounds.height, side, self.size.get())
        else {
            return;
        };
        let flipped = self.container.isFlipped();
        let rect = |f: Frame| {
            let y = if flipped {
                bounds.height - f.y - f.height
            } else {
                f.y
            };
            NSRect::new(NSPoint::new(f.x, y), NSSize::new(f.width, f.height))
        };
        // The tools keep their size as the tab resizes. The page takes the rest.
        let edge = match (side, flipped) {
            (DockSide::Bottom, false) => NSAutoresizingMaskOptions::ViewMaxYMargin,
            (DockSide::Bottom, true) => NSAutoresizingMaskOptions::ViewMinYMargin,
            _ => NSAutoresizingMaskOptions::ViewMinXMargin,
        };
        let along = if side == DockSide::Bottom {
            NSAutoresizingMaskOptions::ViewWidthSizable
        } else {
            NSAutoresizingMaskOptions::ViewHeightSizable
        };
        self.page.setFrame(rect(layout.page));
        self.tools.setFrame(rect(layout.tools));
        self.tools.setAutoresizingMask(edge | along);
        self.rule.setFrame(rect(layout.rule));
        self.rule.setAutoresizingMask(edge | along);
        self.grip.setFrame(rect(layout.grip));
        self.grip.setAutoresizingMask(edge | along);
    }

    /// Gives the page the whole tab view, following it as it resizes.
    fn fill_with_page(&self) {
        self.page.setFrame(self.container.bounds());
        self.page.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
    }

    /// Puts the tools in a window of their own, made the first time.
    fn open_window(&self, mtm: MainThreadMarker) {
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
            devtools_dock::MIN_TOOLS,
            devtools_dock::MIN_TOOLS,
        ));
        if !window.setFrameUsingName(&NSString::from_str(WINDOW_AUTOSAVE)) {
            window.center();
        }
        window.setFrameAutosaveName(&NSString::from_str(WINDOW_AUTOSAVE));
        self.tools.removeFromSuperview();
        self.tools.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        if let Some(content) = window.contentView() {
            self.tools.setFrame(content.bounds());
            content.addSubview(&self.tools);
        }
        let observer = watch_close(&window, self.me.clone());
        window.makeKeyAndOrderFront(None);
        *self.window.borrow_mut() = Some(ToolsWindow { window, observer });
    }

    fn remove(&self) {
        if self.removed.replace(true) {
            return;
        }
        if let Some(w) = self.window.borrow_mut().take() {
            w.close();
        }
        self.tools.removeFromSuperview();
        self.rule.removeFromSuperview();
        self.grip.removeFromSuperview();
        self.watch.removeFromSuperview();
        self.fill_with_page();
    }
}

/// Calls `on_closed` when the human closes the tools window.
fn watch_close(
    window: &NSWindow,
    dock: Weak<Inner>,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        if let Some(inner) = dock.upgrade() {
            // The window is closing itself: forget it without closing it again.
            if let Some(w) = inner.window.borrow_mut().take() {
                let center = NSNotificationCenter::defaultCenter();
                let observer: &AnyObject = w.observer.as_ref();
                // SAFETY: the observer is the token `addObserverForName` returned.
                unsafe { center.removeObserver(observer) };
            }
            (inner.on_closed)();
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

/// Drags the rule between page and tools, and shows the resize pointer over it.
fn grip_event(dock: &Weak<Inner>, event: ViewEvent) -> bool {
    let Some(inner) = dock.upgrade() else {
        return false;
    };
    let ViewEvent::Pointer { kind, .. } = event else {
        return false;
    };
    let side = inner.side.get();
    let at = NSEvent::mouseLocation();
    match kind {
        Pointer::Moved => set_cursor(resize_cursor(side)),
        Pointer::Exited => {
            if inner.drag.get().is_none() {
                set_cursor(Cursor::Arrow);
            }
        }
        Pointer::Down => inner.drag.set(Some((at, current_size(&inner)))),
        Pointer::Dragged => {
            let Some((start, size)) = inner.drag.get() else {
                return true;
            };
            let size = devtools_dock::dragged(side, size, at.x - start.x, at.y - start.y);
            inner.size.set(clamped(&inner, size));
            inner.lay_out();
            set_cursor(resize_cursor(side));
        }
        Pointer::Up => {
            if inner.drag.take().is_some() {
                (inner.on_change)(side, inner.size.get());
            }
        }
        Pointer::Secondary | Pointer::Middle => return false,
    }
    true
}

/// The size the tools have now, after clamping to the tab view.
fn current_size(inner: &Inner) -> f64 {
    clamped(inner, inner.size.get())
}

fn clamped(inner: &Inner, size: f64) -> f64 {
    let bounds = inner.container.bounds().size;
    let extent = if inner.side.get() == DockSide::Bottom {
        bounds.height
    } else {
        bounds.width
    };
    devtools_dock::clamp(size, extent)
}

fn resize_cursor(side: DockSide) -> Cursor {
    if side == DockSide::Bottom {
        Cursor::ResizeUpDown
    } else {
        Cursor::Resize
    }
}
