//! DevTools on the stage: docked along the page's right or bottom edge with a
//! rule the human drags, or in a window of their own. Moving between them moves
//! the view, so DevTools keep their state.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly as _, Message as _};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSEvent, NSView, NSWindow, NSWindowStyleMask,
    NSWindowWillCloseNotification,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSOperationQueue, NSPoint, NSRect, NSSize, NSString,
};

use super::Inner;
use crate::mac::cursor::{Cursor, set_cursor};
use crate::mac::style::color;
use crate::mac::views::{EventView, Fill, Pointer, Source, Surface, ViewEvent};
use crate::model::devtools_dock::{self, DockSide, Frame};
use crate::tokens::Color;

/// The tools window's size the first time it opens, in points. Later it opens
/// where the human left it.
const WINDOW_SIZE: NSSize = NSSize::new(1000.0, 720.0);

/// Where AppKit keeps the tools window's place between launches.
const WINDOW_AUTOSAVE: &str = "tandem.devtools";

/// Title of the tools window.
const WINDOW_TITLE: &str = "Developer tools";

/// The tools window, and the observer that hears it close.
struct ToolsWindow {
    window: Retained<NSWindow>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl ToolsWindow {
    /// Stops listening, then closes the window. Closing it this way never closes
    /// the tools.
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

/// DevTools placed on one tab's stage.
pub(super) struct Tools {
    view: Retained<NSView>,
    rule: Retained<Surface>,
    grip: Retained<EventView>,
    window: RefCell<Option<ToolsWindow>>,
    side: Cell<DockSide>,
    /// The docked size for the current side, as asked for. The layout clamps it.
    size: Cell<f64>,
    /// Where a drag of the rule started, in screen points, and the size then.
    drag: Cell<Option<(NSPoint, f64)>>,
    on_change: Rc<dyn Fn(DockSide, f64)>,
    on_closed: Rc<dyn Fn()>,
}

impl Tools {
    pub(super) fn new(
        mtm: MainThreadMarker,
        stage: &Rc<Inner>,
        view: &NSView,
        side: DockSide,
        size: f64,
        on_change: Rc<dyn Fn(DockSide, f64)>,
        on_closed: Rc<dyn Fn()>,
    ) -> Self {
        let rule = Surface::decoration(mtm, Fill::Separator, 0.0);
        let grip = EventView::new(mtm, Source::DevTools, true, false);
        grip.track_pointer();
        let weak = stage.me.clone();
        grip.set_handler(Box::new(move |_, event| grip_event(&weak, event)));
        Self {
            view: view.retain(),
            rule,
            grip,
            window: RefCell::new(None),
            side: Cell::new(side),
            size: Cell::new(size),
            drag: Cell::new(None),
            on_change,
            on_closed,
        }
    }

    pub(super) fn side(&self) -> DockSide {
        self.side.get()
    }

    pub(super) fn set_side(&self, side: DockSide, size: f64) {
        self.side.set(side);
        self.size.set(size);
    }

    pub(super) fn bring_forward(&self) {
        if let Some(w) = self.window.borrow().as_ref() {
            w.window.makeKeyAndOrderFront(None);
        }
    }

    /// Puts DevTools in the tab's view or in their window, as their side says.
    pub(super) fn place(&self, mtm: MainThreadMarker, stage: &Inner) {
        if self.side.get() == DockSide::Window {
            self.rule.removeFromSuperview();
            self.grip.removeFromSuperview();
            self.open_window(mtm, stage);
            return;
        }
        if let Some(w) = self.window.borrow_mut().take() {
            self.view.removeFromSuperview();
            w.close();
        }
        stage.add_above(&self.view, &stage.page);
        stage.add_above(&self.rule, &self.view);
        // The grip goes on top of anything laid over the page since.
        self.grip.removeFromSuperview();
        stage.container.addSubview(&self.grip);
    }

    /// Lays out docked DevTools in a tab view of `bounds`. Returns the room left
    /// for the page, or `None` when DevTools are in their window.
    pub(super) fn lay_out(&self, stage: &Inner, bounds: NSSize) -> Option<Frame> {
        let layout = devtools_dock::layout(
            bounds.width,
            bounds.height,
            self.side.get(),
            self.size.get(),
        )?;
        for view in [&*self.view, &**self.rule, &**self.grip] {
            view.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
        }
        self.view.setFrame(stage.rect(layout.tools));
        self.rule.setFrame(stage.rect(layout.rule));
        self.grip.setFrame(stage.rect(layout.grip));
        Some(layout.page)
    }

    /// Takes DevTools off the stage, closing their window if they are in one.
    pub(super) fn remove(self) {
        if let Some(w) = self.window.take() {
            w.close();
        }
        self.view.removeFromSuperview();
        self.rule.removeFromSuperview();
        self.grip.removeFromSuperview();
    }

    /// Puts DevTools in a window of their own, made the first time.
    fn open_window(&self, mtm: MainThreadMarker, stage: &Inner) {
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
        self.view.removeFromSuperview();
        self.view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        if let Some(content) = window.contentView() {
            self.view.setFrame(content.bounds());
            content.addSubview(&self.view);
        }
        let observer = watch_close(&window, stage.me.clone());
        window.makeKeyAndOrderFront(None);
        *self.window.borrow_mut() = Some(ToolsWindow { window, observer });
    }
}

/// Tells the stage's owner when the human closes the tools window.
fn watch_close(
    window: &NSWindow,
    stage: Weak<Inner>,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let Some(stage) = stage.upgrade() else { return };
        let closed = stage.tools.borrow().as_ref().map(|t| {
            // The window is closing itself: forget it without closing it again.
            if let Some(w) = t.window.borrow_mut().take() {
                forget_observer(&w.observer);
            }
            Rc::clone(&t.on_closed)
        });
        if let Some(closed) = closed {
            closed();
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    let object: &AnyObject = window.as_ref();
    // SAFETY: the object is the window the notification names, and the main queue
    // runs the block on the main thread, where the stage lives.
    unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWindowWillCloseNotification),
            Some(object),
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    }
}

/// Drags the rule between page and DevTools, and shows the resize pointer over it.
fn grip_event(stage: &Weak<Inner>, event: ViewEvent) -> bool {
    let Some(stage) = stage.upgrade() else {
        return false;
    };
    let ViewEvent::Pointer { kind, .. } = event else {
        return false;
    };
    let at = NSEvent::mouseLocation();
    let bounds = stage.container.bounds().size;
    let changed = {
        let tools = stage.tools.borrow();
        let Some(t) = tools.as_ref() else {
            return false;
        };
        let side = t.side.get();
        let extent = if side == DockSide::Bottom {
            bounds.height
        } else {
            bounds.width
        };
        let cursor = if side == DockSide::Bottom {
            Cursor::ResizeUpDown
        } else {
            Cursor::Resize
        };
        match kind {
            Pointer::Moved => {
                set_cursor(cursor);
                None
            }
            Pointer::Exited => {
                if t.drag.get().is_none() {
                    set_cursor(Cursor::Arrow);
                }
                None
            }
            Pointer::Down => {
                let size = devtools_dock::clamp(t.size.get(), extent);
                t.drag.set(Some((at, size)));
                None
            }
            Pointer::Dragged => {
                if let Some((start, size)) = t.drag.get() {
                    let size = devtools_dock::dragged(side, size, at.x - start.x, at.y - start.y);
                    t.size.set(devtools_dock::clamp(size, extent));
                    set_cursor(cursor);
                }
                Some(None)
            }
            Pointer::Up => t
                .drag
                .take()
                .map(|_| Some((Rc::clone(&t.on_change), side, t.size.get()))),
            Pointer::Secondary | Pointer::Middle => return false,
        }
    };
    match changed {
        // Dragging: lay out again as the rule moves.
        Some(None) => stage.lay_out(),
        // Let go: keep the size.
        Some(Some((on_change, side, size))) => on_change(side, size),
        None => {}
    }
    true
}
