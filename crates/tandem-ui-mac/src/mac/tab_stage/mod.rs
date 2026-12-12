//! [`TabStage`]: what sits around a tab's page for the human building a site.
//! Developer tools, docked beside the page or in a window of their own, and the
//! device view, which shows the page at another screen's size.
//!
//! They share the tab's view. DevTools take their side of it, and the device view
//! works in the room that leaves. The engine makes the page and the DevTools views.
//! This only places them. The layouts are plain data in
//! [`crate::model::devtools_dock`] and [`crate::model::device_view`].

mod device;
mod tools;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView, NSWindowOrderingMode};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::views::{EventView, Source, ViewEvent};
use crate::model::device_view::DeviceState;
use crate::model::devtools_dock::{DockSide, Frame};

/// Runs `f` on the next turn of the main loop, after the event in hand is done
/// with the views it came through.
fn later(f: impl FnOnce() + 'static) {
    super::main_queue::ticket(move |()| f()).complete(());
}

struct Inner {
    /// A weak handle to this, for the handlers it hands out.
    me: Weak<Inner>,
    container: Retained<NSView>,
    page: Retained<NSView>,
    /// Under everything, filling the tab's view, to hear it resize.
    watch: Retained<EventView>,
    tools: RefCell<Option<tools::Tools>>,
    device: RefCell<Option<device::Device>>,
}

/// The page's surroundings in one tab. Dropping it takes them away and gives the
/// page the whole tab again.
pub struct TabStage {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for TabStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TabStage")
            .field("tools", &self.tools_side())
            .field("device", &self.device())
            .finish_non_exhaustive()
    }
}

impl TabStage {
    /// A stage for `page`, which fills `container`, the tab's view.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, container: &NSView, page: &NSView) -> Self {
        let watch = EventView::new(mtm, Source::DevTools, false, true);
        let inner = Rc::new_cyclic(|me| Inner {
            me: me.clone(),
            container: container.retain(),
            page: page.retain(),
            watch,
            tools: RefCell::new(None),
            device: RefCell::new(None),
        });
        let weak = inner.me.clone();
        inner.watch.set_handler(Box::new(move |_, event| {
            if let (ViewEvent::Resized, Some(inner)) = (event, weak.upgrade()) {
                inner.lay_out();
            }
            false
        }));
        inner.watch.setFrame(container.bounds());
        inner.watch.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        container.addSubview_positioned_relativeTo(&inner.watch, NSWindowOrderingMode::Below, None);
        Self { inner }
    }

    /// Places DevTools' `view` on `side`, docked at `size`. `on_change` hears the
    /// human move or resize them. `on_closed` hears them close the tools window.
    pub fn show_tools(
        &self,
        mtm: MainThreadMarker,
        view: &NSView,
        side: DockSide,
        size: f64,
        on_change: impl Fn(DockSide, f64) + 'static,
        on_closed: impl Fn() + 'static,
    ) {
        let tools = tools::Tools::new(
            mtm,
            &self.inner,
            view,
            side,
            size,
            Rc::new(on_change),
            Rc::new(on_closed),
        );
        let old = self.inner.tools.replace(Some(tools));
        if let Some(old) = old {
            old.remove();
        }
        self.inner.place_tools(mtm);
    }

    /// Takes DevTools away.
    pub fn hide_tools(&self) {
        let old = self.inner.tools.take();
        if let Some(old) = old {
            old.remove();
        }
        self.inner.lay_out();
    }

    /// Where DevTools sit, while shown.
    #[must_use]
    pub fn tools_side(&self) -> Option<DockSide> {
        self.inner.tools.borrow().as_ref().map(tools::Tools::side)
    }

    /// Moves DevTools to `side`, docked at `size`.
    pub fn move_tools(&self, mtm: MainThreadMarker, side: DockSide, size: f64) {
        if let Some(t) = self.inner.tools.borrow().as_ref() {
            t.set_side(side, size);
        }
        self.inner.place_tools(mtm);
    }

    /// Brings the tools window forward, when DevTools are in one.
    pub fn bring_tools_forward(&self) {
        if let Some(t) = self.inner.tools.borrow().as_ref() {
            t.bring_forward();
        }
    }

    /// Shows the page as `state`. `on_change` hears the human pick another size,
    /// and the scale the page is drawn at whenever it changes. `on_close` hears them
    /// close the device view.
    pub fn show_device(
        &self,
        mtm: MainThreadMarker,
        state: DeviceState,
        on_change: impl Fn(DeviceState, f64) + 'static,
        on_close: impl Fn() + 'static,
    ) {
        let device = device::Device::new(
            mtm,
            &self.inner,
            state,
            Rc::new(on_change),
            Rc::new(on_close),
        );
        let old = self.inner.device.replace(Some(device));
        if let Some(old) = old {
            old.remove();
        }
        self.inner.lay_out();
    }

    /// Takes the device view away. The page fills its room again.
    pub fn hide_device(&self) {
        let old = self.inner.device.take();
        if let Some(old) = old {
            old.remove();
        }
        self.inner.lay_out();
    }

    /// The size the page is shown at, while the device view is on.
    #[must_use]
    pub fn device(&self) -> Option<DeviceState> {
        self.inner
            .device
            .borrow()
            .as_ref()
            .map(device::Device::state)
    }

    /// True when neither DevTools nor the device view are shown.
    #[must_use]
    pub fn is_bare(&self) -> bool {
        self.inner.tools.borrow().is_none() && self.inner.device.borrow().is_none()
    }
}

impl Drop for TabStage {
    fn drop(&mut self) {
        if let Some(t) = self.inner.tools.take() {
            t.remove();
        }
        if let Some(d) = self.inner.device.take() {
            d.remove();
        }
        self.inner.watch.removeFromSuperview();
        self.inner.fill_with_page();
    }
}

impl Inner {
    /// Puts DevTools where their side says, then lays the tab out.
    fn place_tools(&self, mtm: MainThreadMarker) {
        if let Some(t) = self.tools.borrow().as_ref() {
            t.place(mtm, self);
        }
        self.lay_out();
    }

    /// Lays out the tab's view for its current size: docked DevTools, then the
    /// device view in the room left, then the page.
    fn lay_out(&self) {
        let bounds = self.container.bounds().size;
        let mut region = Frame {
            x: 0.0,
            y: 0.0,
            width: bounds.width,
            height: bounds.height,
        };
        if let Some(t) = self.tools.borrow().as_ref()
            && let Some(page) = t.lay_out(self, bounds)
        {
            region = page;
        }
        let page = match self.device.borrow().as_ref() {
            Some(d) => d.lay_out(self, region),
            None => region,
        };
        self.page
            .setAutoresizingMask(NSAutoresizingMaskOptions::empty());
        self.page.setFrame(self.rect(page));
    }

    /// A model frame as an AppKit one in the tab's view, flipped if the view is.
    fn rect(&self, f: Frame) -> NSRect {
        let height = self.container.bounds().size.height;
        let y = if self.container.isFlipped() {
            height - f.y - f.height
        } else {
            f.y
        };
        NSRect::new(NSPoint::new(f.x, y), NSSize::new(f.width, f.height))
    }

    /// Adds `view` to the tab's view just above `above`, unless it is there already.
    fn add_above(&self, view: &NSView, above: &NSView) {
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

    /// Gives the page the whole tab view, following it as it resizes.
    fn fill_with_page(&self) {
        self.page.setFrame(self.container.bounds());
        self.page.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
    }
}
