//! Prompts attached to one tab: JavaScript dialogs and site permission requests.
//!
//! A [`TabPrompt`] draws a sheet card over a page's view. It lives in that tab's view
//! hierarchy, so it hides when you switch tabs and comes back with the tab. Other tabs
//! and the chrome stay usable.
//!
//! - A modal prompt (a JavaScript dialog) covers the page with a flat paper scrim, as
//!   the page is blocked until you answer.
//! - A non-modal prompt (a permission request) is just the card, near the top of the
//!   page. The page keeps working.
//!
//! Return accepts. Escape declines, or dismisses an alert. Buttons stay in ink. Only
//! the line naming an agent uses the accent, in mono.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAutoresizingMaskOptions, NSEvent, NSFocusRingType,
    NSLineBreakMode, NSResponder, NSTextField, NSView,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

use super::style::{FADE_DURATION, animate, color, font, is_dark, label, resolved, text_width};
use super::views::{Fill, Surface};
use crate::tokens::{Color, Face, TypeStyle, Weight, prompt, radius, space, text};

/// What a prompt says and offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSpec {
    /// The agent driving the tab, named above the title.
    pub agent: Option<String>,
    /// One line in the title style.
    pub title: String,
    /// Body text. May be empty.
    pub message: String,
    /// Starting text of an input field. `None` for no field.
    pub input: Option<String>,
    /// The button that accepts.
    pub accept: String,
    /// The button that declines, if there is a choice.
    pub decline: Option<String>,
    /// Blocks the page with a scrim until answered.
    pub modal: bool,
}

/// Called once with whether the human accepted, and the field's text.
pub type OnAnswer = Box<dyn FnOnce(bool, String)>;

/// Height of a button and of the input field.
const CONTROL_HEIGHT: f64 = 28.0;

/// Smallest button width, so short labels like "OK" still make a fair target.
const MIN_BUTTON: f64 = 72.0;

/// Tallest the page's message may grow before it is cut off.
const MAX_MESSAGE: f64 = 240.0;

/// Escape, Return and keypad Enter.
const KEY_ESCAPE: u16 = 53;
const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;

struct Button {
    view: Retained<NSView>,
    accept: bool,
}

/// Instance variables of [`PromptView`].
pub(crate) struct PromptIvars {
    modal: bool,
    has_decline: bool,
    over: Retained<NSView>,
    card: RefCell<Option<Retained<Surface>>>,
    buttons: RefCell<Vec<Button>>,
    field_box: RefCell<Option<Retained<NSView>>>,
    field: RefCell<Option<Retained<NSTextField>>>,
    pressed: Cell<Option<bool>>,
    on_answer: RefCell<Option<OnAnswer>>,
}

define_class!(
    // SAFETY: NSView may be subclassed. Every override matches AppKit's signature,
    // and the ivars need no special drop handling.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemPromptView"]
    #[ivars = PromptIvars]
    pub(crate) struct PromptView;

    impl PromptView {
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
            let in_field = self.ivars().field.borrow().as_ref().is_some_and(|field| {
                let frame = field.convertRect_toView(field.bounds(), Some(self));
                contains(frame, local)
            });
            if in_field {
                // SAFETY: NSView's own hitTest: finds the field or its editor.
                return unsafe { msg_send![super(self), hitTest: point] };
            }
            if contains(self.bounds(), local) {
                // Every other click inside is ours: buttons, or the scrim that blocks
                // the page while a dialog is open.
                let me: &NSView = self;
                std::ptr::from_ref(me).cast_mut()
            } else {
                std::ptr::null_mut()
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().pressed.set(self.button_at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let pressed = self.ivars().pressed.take();
            if let Some(accept) = pressed.filter(|p| self.button_at(event) == Some(*p)) {
                self.answer(accept);
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                KEY_RETURN | KEY_ENTER => self.answer(true),
                KEY_ESCAPE => self.escape(),
                // SAFETY: passes other keys on to NSView's own keyDown:.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }

        /// Escape from inside the text field.
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            self.escape();
        }

        /// Return from inside the text field.
        #[unsafe(method(submit:))]
        fn submit(&self, _sender: Option<&AnyObject>) {
            self.answer(true);
        }
    }

    unsafe impl NSObjectProtocol for PromptView {}
);

fn contains(rect: NSRect, p: NSPoint) -> bool {
    p.x >= rect.origin.x
        && p.y >= rect.origin.y
        && p.x <= rect.origin.x + rect.size.width
        && p.y <= rect.origin.y + rect.size.height
}

impl PromptView {
    fn button_at(&self, event: &NSEvent) -> Option<bool> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        self.ivars().buttons.borrow().iter().find_map(|b| {
            let frame = b.view.convertRect_toView(b.view.bounds(), Some(self));
            contains(frame, point).then_some(b.accept)
        })
    }

    fn escape(&self) {
        // An alert has nothing to decline. Escape closes it, as OK would.
        self.answer(!self.ivars().has_decline);
    }

    /// Paints what `Surface` cannot: the scrim and the buttons. Runs again whenever
    /// the appearance changes.
    fn paint(&self) {
        let dark = is_dark(&self.effectiveAppearance());
        if let Some(layer) = self.layer() {
            let scrim = self
                .ivars()
                .modal
                .then(|| resolved(Color::Paper, dark, prompt::SCRIM_OPACITY).CGColor());
            layer.setBackgroundColor(scrim.as_deref());
        }
        for button in self.ivars().buttons.borrow().iter() {
            if let Some(layer) = button.view.layer() {
                let fill = if button.accept {
                    Color::Ink
                } else {
                    Color::Wash
                };
                layer.setBackgroundColor(Some(&resolved(fill, dark, 1.0).CGColor()));
            }
        }
        if let Some(layer) = self
            .ivars()
            .field_box
            .borrow()
            .as_ref()
            .and_then(|b| b.layer())
        {
            layer.setBackgroundColor(Some(&resolved(Color::Wash, dark, 1.0).CGColor()));
        }
    }

    fn answer(&self, accept: bool) {
        let Some(on_answer) = self.ivars().on_answer.take() else {
            return;
        };
        let text = self
            .ivars()
            .field
            .borrow()
            .as_ref()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let window = self.window();
        self.removeFromSuperview();
        // Give the page its keyboard back.
        if let Some(window) = window {
            window.makeFirstResponder(Some(&self.ivars().over));
        }
        on_answer(accept, text);
    }
}

/// A prompt shown over one tab's page. Removes itself once answered.
pub struct TabPrompt {
    view: Retained<PromptView>,
}

impl std::fmt::Debug for TabPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TabPrompt")
            .field("open", &self.is_open())
            .finish()
    }
}

impl TabPrompt {
    /// Draws `spec` over `over`, the page's view, and takes keyboard focus if the
    /// page is on screen. `on_answer` runs once, when the human answers.
    #[must_use]
    pub fn show(
        mtm: MainThreadMarker,
        over: &NSView,
        spec: &PromptSpec,
        on_answer: OnAnswer,
    ) -> Self {
        let this = PromptView::alloc(mtm).set_ivars(PromptIvars {
            modal: spec.modal,
            has_decline: spec.decline.is_some(),
            over: over.retain(),
            card: RefCell::new(None),
            buttons: RefCell::new(Vec::new()),
            field_box: RefCell::new(None),
            field: RefCell::new(None),
            pressed: Cell::new(None),
            on_answer: RefCell::new(Some(on_answer)),
        });
        // SAFETY: initWithFrame: is NSView's designated initializer.
        let view: Retained<PromptView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setWantsLayer(true);

        let width = prompt::WIDTH
            .min(over.frame().size.width - 2.0 * space::S16)
            .max(240.0);
        let (card, height) = build_card(mtm, &view, spec, width);
        place(&view, &card, over, spec.modal, NSSize::new(width, height));
        *view.ivars().card.borrow_mut() = Some(card);
        view.setNeedsDisplay(true);

        view.setAlphaValue(0.0);
        animate(FADE_DURATION, || view.setAlphaValue(1.0));

        let prompt = Self { view };
        prompt.focus();
        prompt
    }

    /// Takes keyboard focus, if the tab is on screen. Call when the tab is shown again.
    pub fn focus(&self) {
        let view = &self.view;
        let Some(window) = view.window() else {
            return;
        };
        if view.isHiddenOrHasHiddenAncestor() || !self.is_open() {
            return;
        }
        match view.ivars().field.borrow().as_ref() {
            Some(field) => window.makeFirstResponder(Some(field)),
            None => window.makeFirstResponder(Some(view)),
        };
    }

    /// True until the human answers or [`TabPrompt::dismiss`] runs.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.view.ivars().on_answer.borrow().is_some()
    }

    /// Removes the prompt without an answer. `on_answer` is dropped, not called.
    pub fn dismiss(&self) {
        drop(self.view.ivars().on_answer.take());
        self.view.removeFromSuperview();
    }
}

/// Puts the prompt in `over`'s superview, above it, or inside `over` when it has none.
fn place(view: &PromptView, card: &Surface, over: &NSView, modal: bool, card_size: NSSize) {
    // SAFETY: reads the page view's superview on the main thread.
    let (parent, area) = match unsafe { over.superview() } {
        Some(parent) => (parent, over.frame()),
        None => (over.retain(), over.bounds()),
    };
    let flipped = parent.isFlipped();
    let left =
        NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMaxXMargin;
    // Keep the card at the top of the page as it resizes.
    let pin_top = if flipped {
        NSAutoresizingMaskOptions::ViewMaxYMargin
    } else {
        NSAutoresizingMaskOptions::ViewMinYMargin
    };
    let x = ((area.size.width - card_size.width) / 2.0).round();
    if modal {
        view.setFrame(area);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // The prompt view is flipped, so the card's top is always `S24` down.
        card.setFrame(NSRect::new(NSPoint::new(x, space::S24), card_size));
        card.setAutoresizingMask(left | NSAutoresizingMaskOptions::ViewMaxYMargin);
    } else {
        let top = space::S12;
        let y = if flipped {
            area.origin.y + top
        } else {
            area.origin.y + area.size.height - top - card_size.height
        };
        view.setFrame(NSRect::new(NSPoint::new(area.origin.x + x, y), card_size));
        view.setAutoresizingMask(left | pin_top);
        card.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), card_size));
    }
    parent.addSubview_positioned_relativeTo(
        view,
        objc2_app_kit::NSWindowOrderingMode::Above,
        if Retained::as_ptr(&parent) == std::ptr::from_ref(over) {
            None
        } else {
            Some(over)
        },
    );
}

/// A label that wraps onto as many lines as it needs, up to `max_height`.
fn wrapping(
    mtm: MainThreadMarker,
    s: &str,
    style: TypeStyle,
    tint: Color,
    width: f64,
    max_height: f64,
) -> (Retained<NSTextField>, f64) {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(s), mtm);
    field.setFont(Some(&font(mtm, style, Face::Ui)));
    field.setTextColor(Some(&color(tint)));
    field.setSelectable(false);
    field.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, max_height));
    let height = field
        .cell()
        .map_or(style.line, |c| c.cellSizeForBounds(bounds).height.ceil())
        .min(max_height);
    (field, height)
}

/// Builds the card and returns it with its height.
fn build_card(
    mtm: MainThreadMarker,
    view: &PromptView,
    spec: &PromptSpec,
    width: f64,
) -> (Retained<Surface>, f64) {
    let card = Surface::new(mtm, Fill::Sheet, radius::SHEET);
    card.set_shadow(true);
    view.addSubview(&card);

    let pad = space::S24;
    let inner = width - 2.0 * pad;
    let mut y = pad;

    if let Some(agent) = &spec.agent {
        // The agent speaks in mono and in the accent.
        let line = label(
            mtm,
            &format!("{agent} is asking"),
            text::CAPTION,
            Face::Mono,
            Color::Accent,
        );
        let h = line.intrinsicContentSize().height.ceil();
        line.setFrame(NSRect::new(NSPoint::new(pad, y), NSSize::new(inner, h)));
        card.addSubview(&line);
        y += h + space::S8;
    }

    let (title, h) = wrapping(
        mtm,
        &spec.title,
        text::TITLE,
        Color::Ink,
        inner,
        MAX_MESSAGE,
    );
    title.setFrame(NSRect::new(NSPoint::new(pad, y), NSSize::new(inner, h)));
    card.addSubview(&title);
    y += h;

    if !spec.message.is_empty() {
        y += space::S8;
        let (message, h) = wrapping(
            mtm,
            &spec.message,
            text::BODY,
            Color::Ink2,
            inner,
            MAX_MESSAGE,
        );
        message.setFrame(NSRect::new(NSPoint::new(pad, y), NSSize::new(inner, h)));
        card.addSubview(&message);
        y += h;
    }

    if let Some(initial) = &spec.input {
        y += space::S16;
        let field_box = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(pad, y), NSSize::new(inner, CONTROL_HEIGHT)),
        );
        field_box.setWantsLayer(true);
        if let Some(layer) = field_box.layer() {
            layer.setCornerRadius(radius::CONTROL);
        }
        let field = NSTextField::textFieldWithString(&NSString::from_str(initial), mtm);
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        field.setTextColor(Some(&color(Color::Ink)));
        let fh = field.intrinsicContentSize().height.ceil();
        field.setFrame(NSRect::new(
            NSPoint::new(space::S8, ((CONTROL_HEIGHT - fh) / 2.0).round()),
            NSSize::new(inner - 2.0 * space::S8, fh),
        ));
        // SAFETY: `submit:` is defined on PromptView and takes one object argument.
        unsafe {
            field.setTarget(Some(view));
            field.setAction(Some(sel!(submit:)));
        }
        field_box.addSubview(&field);
        card.addSubview(&field_box);
        *view.ivars().field.borrow_mut() = Some(field);
        *view.ivars().field_box.borrow_mut() = Some(field_box);
        y += CONTROL_HEIGHT;
    }

    y += space::S24;
    let button_style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let mut right = width - pad;
    let choices = std::iter::once((spec.accept.as_str(), true))
        .chain(spec.decline.as_deref().map(|d| (d, false)));
    for (title, accept) in choices {
        // Your answer is your action, so the buttons are ink, never the accent.
        let tint = if accept { Color::Sheet } else { Color::Ink };
        let name = label(mtm, title, button_style, Face::Ui, tint);
        let w = (text_width(&name) + 2.0 * space::S16).max(MIN_BUTTON);
        right -= w;
        let button = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(right, y), NSSize::new(w, CONTROL_HEIGHT)),
        );
        button.setWantsLayer(true);
        if let Some(layer) = button.layer() {
            layer.setCornerRadius(radius::CONTROL);
        }
        let lh = name.intrinsicContentSize().height.ceil();
        name.setFrame(NSRect::new(
            NSPoint::new(0.0, ((CONTROL_HEIGHT - lh) / 2.0).round()),
            NSSize::new(w, lh),
        ));
        super::style::center_text(&name);
        button.addSubview(&name);
        card.addSubview(&button);
        view.ivars().buttons.borrow_mut().push(Button {
            view: button,
            accept,
        });
        right -= space::S8;
    }
    y += CONTROL_HEIGHT + pad;
    (card, y)
}
