//! The page a tab shows when its own cannot load: a failed load, a broken certificate
//! or a crash. See [`crate::model::problem`] for the copy and choices.
//!
//! A [`ProblemPage`] covers the tab's view with the page sheet, so whatever Chromium
//! drew underneath, blank or its own error page, never shows. It lives in the tab's
//! view, so it hides and comes back with the tab. The buttons are yours, so they are
//! ink: the first filled, the other on `wash`. Return picks the first.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAutoresizingMaskOptions, NSEvent, NSResponder, NSView,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize};

use super::prompt::wrapping;
use super::style::{FADE_DURATION, animate, center_text, is_dark, label, resolved, text_width};
use crate::model::problem::{PageProblem, ProblemAction};
use crate::tokens::{Color, Face, TypeStyle, Weight, prompt, radius, space, text};

/// Called with the button the human picked.
pub type OnProblemAction = Box<dyn Fn(ProblemAction)>;

/// Height of a button.
const BUTTON_HEIGHT: f64 = 28.0;

/// Smallest button width, matching the prompt card.
const MIN_BUTTON: f64 = 72.0;

/// Tallest the message may grow.
const MAX_MESSAGE: f64 = 160.0;

/// Return and keypad Enter.
const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;

struct Button {
    view: Retained<NSView>,
    action: ProblemAction,
    filled: bool,
}

/// Instance variables of [`ProblemView`].
pub(crate) struct ProblemIvars {
    buttons: RefCell<Vec<Button>>,
    pressed: Cell<Option<ProblemAction>>,
    primary: ProblemAction,
    on_action: OnProblemAction,
}

define_class!(
    // SAFETY: NSView may be subclassed. Every override matches AppKit's signature,
    // and the ivars need no special drop handling.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemProblemView"]
    #[ivars = ProblemIvars]
    pub(crate) struct ProblemView;

    impl ProblemView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            self.paint();
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            // SAFETY: reads this view's own superview on the main thread.
            let parent = unsafe { self.superview() };
            let local = self.convertPoint_fromView(point, parent.as_deref());
            if contains(self.bounds(), local) {
                // Every click inside is ours. The page underneath is not usable.
                let me: &NSView = self;
                std::ptr::from_ref(me).cast_mut()
            } else {
                std::ptr::null_mut()
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
            self.ivars().pressed.set(self.button_at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let pressed = self.ivars().pressed.take();
            if let Some(action) = pressed.filter(|p| self.button_at(event) == Some(*p)) {
                (self.ivars().on_action)(action);
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                KEY_RETURN | KEY_ENTER => (self.ivars().on_action)(self.ivars().primary),
                // SAFETY: passes other keys on to NSView's own keyDown:.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }
    }

    unsafe impl NSObjectProtocol for ProblemView {}
);

fn contains(rect: NSRect, p: NSPoint) -> bool {
    p.x >= rect.origin.x
        && p.y >= rect.origin.y
        && p.x <= rect.origin.x + rect.size.width
        && p.y <= rect.origin.y + rect.size.height
}

impl ProblemView {
    fn button_at(&self, event: &NSEvent) -> Option<ProblemAction> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        self.ivars().buttons.borrow().iter().find_map(|b| {
            let frame = b.view.convertRect_toView(b.view.bounds(), Some(self));
            contains(frame, point).then_some(b.action)
        })
    }

    /// The sheet behind everything, and the buttons. Runs again on appearance changes.
    fn paint(&self) {
        let dark = is_dark(&self.effectiveAppearance());
        if let Some(layer) = self.layer() {
            layer.setBackgroundColor(Some(&resolved(Color::Sheet, dark, 1.0).CGColor()));
        }
        for button in self.ivars().buttons.borrow().iter() {
            if let Some(layer) = button.view.layer() {
                let fill = if button.filled {
                    Color::Ink
                } else {
                    Color::Wash
                };
                layer.setBackgroundColor(Some(&resolved(fill, dark, 1.0).CGColor()));
            }
        }
    }
}

/// A problem shown over one tab's page. Removes itself when dropped.
pub struct ProblemPage {
    view: Retained<ProblemView>,
}

impl std::fmt::Debug for ProblemPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProblemPage").finish_non_exhaustive()
    }
}

impl ProblemPage {
    /// Covers `page` with `problem`. `on_action` runs each time a button is picked.
    #[must_use]
    pub fn show(
        mtm: MainThreadMarker,
        page: &NSView,
        problem: &PageProblem,
        on_action: OnProblemAction,
    ) -> Self {
        let this = ProblemView::alloc(mtm).set_ivars(ProblemIvars {
            buttons: RefCell::new(Vec::new()),
            pressed: Cell::new(None),
            primary: problem.primary,
            on_action,
        });
        // SAFETY: initWithFrame: is NSView's designated initializer.
        let view: Retained<ProblemView> =
            unsafe { msg_send![super(this), initWithFrame: page.bounds()] };
        view.setWantsLayer(true);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        build(mtm, &view, problem, page.bounds().size);
        page.addSubview(&view);
        view.setNeedsDisplay(true);
        view.setAlphaValue(0.0);
        animate(FADE_DURATION, || view.setAlphaValue(1.0));
        Self { view }
    }
}

impl Drop for ProblemPage {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
    }
}

/// Lays out the title, message, URL and buttons in a column a little above center.
fn build(mtm: MainThreadMarker, view: &ProblemView, problem: &PageProblem, area: NSSize) {
    let width = prompt::WIDTH.min(area.width - 2.0 * space::S16).max(240.0);
    // Placed top down from 0, then moved as one block once the height is known.
    let mut placed: Vec<Retained<NSView>> = Vec::new();
    let mut y = 0.0;

    let (title, h) = wrapping(
        mtm,
        &problem.title,
        text::HEADING,
        Color::Ink,
        width,
        2.0 * text::HEADING.line,
    );
    title.setFrame(NSRect::new(NSPoint::new(0.0, y), NSSize::new(width, h)));
    placed.push(Retained::into_super(Retained::into_super(title)));
    y += h + space::S8;

    let (message, h) = wrapping(
        mtm,
        &problem.message,
        text::BODY,
        Color::Ink2,
        width,
        MAX_MESSAGE,
    );
    message.setFrame(NSRect::new(NSPoint::new(0.0, y), NSSize::new(width, h)));
    placed.push(Retained::into_super(Retained::into_super(message)));
    y += h;

    if !problem.url.is_empty() && problem.url != "about:blank" {
        y += space::S8;
        let url = label(mtm, &problem.url, text::SMALL, Face::Ui, Color::Ink3);
        url.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
        let h = url.intrinsicContentSize().height.ceil();
        url.setFrame(NSRect::new(NSPoint::new(0.0, y), NSSize::new(width, h)));
        placed.push(Retained::into_super(Retained::into_super(url)));
        y += h;
    }

    y += space::S24;
    let button_style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let mut x = 0.0;
    for (i, action) in problem.actions().into_iter().enumerate() {
        let filled = i == 0;
        let tint = if filled { Color::Sheet } else { Color::Ink };
        let name = label(mtm, action.label(), button_style, Face::Ui, tint);
        let w = (text_width(&name) + 2.0 * space::S16).max(MIN_BUTTON);
        let button = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(x, y), NSSize::new(w, BUTTON_HEIGHT)),
        );
        button.setWantsLayer(true);
        if let Some(layer) = button.layer() {
            layer.setCornerRadius(radius::CONTROL);
        }
        let lh = name.intrinsicContentSize().height.ceil();
        name.setFrame(NSRect::new(
            NSPoint::new(0.0, ((BUTTON_HEIGHT - lh) / 2.0).round()),
            NSSize::new(w, lh),
        ));
        center_text(&name);
        button.addSubview(&name);
        placed.push(button.clone());
        view.ivars().buttons.borrow_mut().push(Button {
            view: button,
            action,
            filled,
        });
        x += w + space::S8;
    }
    y += BUTTON_HEIGHT;

    // Sit a little above center, as a quiet empty state does. The view is flipped,
    // so y grows downward. Each piece keeps its place from the top and stays
    // centered as the page resizes.
    let top = ((area.height - y) * 0.4).round().max(space::S48);
    let left = ((area.width - width) / 2.0).round();
    for piece in placed {
        let f = piece.frame();
        piece.setFrame(NSRect::new(
            NSPoint::new(left + f.origin.x, top + f.origin.y),
            f.size,
        ));
        piece.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin
                | NSAutoresizingMaskOptions::ViewMaxXMargin
                | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        view.addSubview(&piece);
    }
}
