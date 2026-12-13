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
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAutoresizingMaskOptions, NSEvent, NSResponder, NSTextField,
    NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize};

mod card;
mod chooser;

use self::card::build_card;
pub(crate) use self::card::{site_tile, wrapping};
pub use self::chooser::ChooserSpec;
use super::style::{FADE_DURATION, animate, is_dark, resolved};
use super::views::{Surface, hit_answer};
use crate::model::pointer::HitRule;
use crate::tokens::{Color, prompt, space};

/// What a prompt says and offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSpec {
    /// The agent driving the tab, named above the title.
    pub agent: Option<String>,
    /// One line in the title style.
    pub title: String,
    /// Body text. May be empty.
    pub message: String,
    /// The site a notice is about, as a tile beside the title. Its card gets a hairline
    /// edge, so it stands clear of a dark page, and [`Self::also`] sits apart on the
    /// left. `None` for none.
    pub site: Option<PromptSite>,
    /// Code to read in full, in mono, in a box that scrolls. `None` for none.
    pub code: Option<String>,
    /// Text fields, in order. Empty for none.
    pub fields: Vec<PromptField>,
    /// The button that accepts. Empty for none, when the rows are the answers.
    pub accept: String,
    /// The button that declines, if there is a choice.
    pub decline: Option<String>,
    /// A third, quieter way to accept, between the two, such as "Allow on this site".
    pub also: Option<String>,
    /// Blocks the page with a scrim until answered.
    pub modal: bool,
    /// Takes keyboard focus when shown, so Return and Escape answer it. A notice
    /// the page did not ask for leaves focus with the page.
    pub takes_focus: bool,
}

/// The tile of the site a prompt is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSite {
    /// Its icon, as image bytes, if tandem has one.
    pub icon: Option<std::sync::Arc<[u8]>>,
    /// The letter in place of an icon.
    pub letter: String,
}

/// One text field on a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PromptField {
    /// Grey text shown while the field is empty.
    pub placeholder: String,
    /// Text the field starts with.
    pub initial: String,
    /// Hides what is typed, for passwords.
    pub secret: bool,
}

/// One row to choose on a [`ChooserSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PromptRow {
    /// The main line, such as an account's name.
    pub name: String,
    /// The line under it, such as the account's email. May be empty.
    pub detail: String,
    /// A round picture beside it, such as the account's profile picture, as image
    /// bytes. Its first letter shows in its place when there is none.
    pub picture: Option<std::sync::Arc<[u8]>>,
    /// A way to more choices, such as "Use another account", drawn quieter.
    pub more: bool,
}

/// Which button the human chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The accept button, or Return.
    Accept,
    /// The [`PromptSpec::also`] button.
    Also,
    /// The decline button, or Escape.
    Decline,
    /// The [`ChooserSpec::rows`] row at this index.
    Row(usize),
}

impl Choice {
    /// True for the accept button.
    #[must_use]
    pub fn accepted(self) -> bool {
        self == Self::Accept
    }
}

/// Called once with the human's choice, and each field's text in order.
pub type OnAnswer = Box<dyn FnOnce(Choice, Vec<String>)>;

/// Height of a button and of the input field.
const CONTROL_HEIGHT: f64 = 28.0;

/// Smallest button width, so short labels like "OK" still make a fair target.
const MIN_BUTTON: f64 = 72.0;

/// Tallest the page's message may grow before it is cut off.
const MAX_MESSAGE: f64 = 240.0;

/// `prompt-code`: tallest the code box grows. Longer code scrolls inside it.
const MAX_CODE: f64 = 280.0;

/// Escape, Return and keypad Enter.
const KEY_ESCAPE: u16 = 53;
const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;

/// How a button paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// Filled with ink: the accepting button.
    Ink,
    /// On wash: the other buttons.
    Wash,
    /// Clear at rest, wash under the pointer: rows and the close button.
    Quiet,
}

struct Button {
    view: Retained<NSView>,
    choice: Choice,
    look: Look,
}

/// Instance variables of [`PromptView`].
pub(crate) struct PromptIvars {
    modal: bool,
    has_decline: bool,
    has_accept: bool,
    over: Retained<NSView>,
    card: RefCell<Option<Retained<Surface>>>,
    buttons: RefCell<Vec<Button>>,
    field_boxes: RefCell<Vec<Retained<NSView>>>,
    fields: RefCell<Vec<Retained<NSTextField>>>,
    pressed: Cell<Option<Choice>>,
    /// The button under the pointer, by index in `buttons`.
    hovered: Cell<Option<usize>>,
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
            let in_field = self.ivars().fields.borrow().iter().any(|field| {
                let frame = field.convertRect_toView(field.bounds(), Some(self));
                contains(frame, local)
            });
            // A field gets NSView's answer, so its editor takes the click. Every
            // other click inside is ours: buttons, or the scrim that blocks the
            // page while a dialog is open.
            let step = HitRule::BlockAround.step(contains(self.bounds(), local), in_field);
            // SAFETY: NSView's own hitTest: finds the field or its editor.
            hit_answer(self, step, || unsafe { msg_send![super(self), hitTest: point] })
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().pressed.set(self.button_at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let pressed = self.ivars().pressed.take();
            if let Some(choice) = pressed.filter(|p| self.button_at(event) == Some(*p)) {
                self.answer(choice);
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let hovered = self.ivars().buttons.borrow().iter().position(|b| {
                let frame = b.view.convertRect_toView(b.view.bounds(), Some(self));
                contains(frame, point)
            });
            if hovered != self.ivars().hovered.get() {
                self.ivars().hovered.set(hovered);
                self.paint();
            }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            if self.ivars().hovered.take().is_some() {
                self.paint();
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                KEY_RETURN | KEY_ENTER => self.submit_key(),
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
            self.submit_key();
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
    fn button_at(&self, event: &NSEvent) -> Option<Choice> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        self.ivars().buttons.borrow().iter().find_map(|b| {
            let frame = b.view.convertRect_toView(b.view.bounds(), Some(self));
            contains(frame, point).then_some(b.choice)
        })
    }

    /// Return accepts, if there is an accept button. A prompt whose rows are the
    /// answers waits for a click on one.
    fn submit_key(&self) {
        if self.ivars().has_accept {
            self.answer(Choice::Accept);
        }
    }

    fn escape(&self) {
        // An alert has nothing to decline. Escape closes it, as OK would.
        if !self.ivars().has_decline && !self.ivars().has_accept {
            return;
        }
        self.answer(if self.ivars().has_decline {
            Choice::Decline
        } else {
            Choice::Accept
        });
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
        let hovered = self.ivars().hovered.get();
        for (i, button) in self.ivars().buttons.borrow().iter().enumerate() {
            if let Some(layer) = button.view.layer() {
                let fill = match button.look {
                    Look::Ink => Some(Color::Ink),
                    Look::Wash => Some(Color::Wash),
                    Look::Quiet => (hovered == Some(i)).then_some(Color::Wash),
                };
                let fill = fill.map(|f| resolved(f, dark, 1.0).CGColor());
                layer.setBackgroundColor(fill.as_deref());
            }
        }
        for field_box in self.ivars().field_boxes.borrow().iter() {
            if let Some(layer) = field_box.layer() {
                layer.setBackgroundColor(Some(&resolved(Color::Wash, dark, 1.0).CGColor()));
            }
        }
    }

    fn answer(&self, choice: Choice) {
        let Some(on_answer) = self.ivars().on_answer.take() else {
            return;
        };
        let text = self
            .ivars()
            .fields
            .borrow()
            .iter()
            .map(|f| f.stringValue().to_string())
            .collect();
        let window = self.window();
        self.removeFromSuperview();
        // Give the page its keyboard back.
        if let Some(window) = window {
            window.makeFirstResponder(Some(&self.ivars().over));
        }
        on_answer(choice, text);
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

/// The frames of the dialogs among `parent`'s subviews, in `root`'s coordinates.
pub(crate) fn prompts_in(parent: &NSView, root: &NSView) -> Vec<crate::model::layout::Rect> {
    parent
        .subviews()
        .iter()
        .filter(|view| view.downcast_ref::<PromptView>().is_some() && !view.isHidden())
        .map(|view| {
            let r = view.convertRect_toView(view.bounds(), Some(root));
            crate::model::layout::Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
        })
        .collect()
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
        let keys = Keys {
            accept: !spec.accept.is_empty(),
            decline: spec.decline.is_some(),
        };
        let view = new_view(mtm, over, spec.modal, keys, on_answer);
        let width = fit(prompt::WIDTH, over);
        let (card, height) = build_card(mtm, &view, spec, width);
        let at = if spec.modal { At::Modal } else { At::Top };
        Self::present(
            view,
            card,
            over,
            at,
            NSSize::new(width, height),
            spec.takes_focus,
        )
    }

    /// Draws a chooser over `over`, the page's view: rows to choose from, such as
    /// accounts to sign in with. `on_answer` runs once, with [`Choice::Row`] for a
    /// row, [`Choice::Accept`] for the primary button and [`Choice::Decline`] for the
    /// close button or Escape.
    #[must_use]
    pub fn show_chooser(
        mtm: MainThreadMarker,
        over: &NSView,
        spec: &ChooserSpec,
        on_answer: OnAnswer,
    ) -> Self {
        let keys = Keys {
            accept: spec.primary.is_some(),
            decline: true,
        };
        let view = new_view(mtm, over, spec.modal, keys, on_answer);
        let width = fit(crate::tokens::sign_in::WIDTH, over);
        let (card, height) = chooser::build(mtm, &view, spec, width);
        // Asked as the page loaded, it waits in the corner, as Chrome's does.
        let at = if spec.modal { At::Modal } else { At::Corner };
        Self::present(
            view,
            card,
            over,
            at,
            NSSize::new(width, height),
            spec.takes_focus,
        )
    }

    fn present(
        view: Retained<PromptView>,
        card: Retained<Surface>,
        over: &NSView,
        at: At,
        size: NSSize,
        takes_focus: bool,
    ) -> Self {
        place(&view, &card, over, at, size);
        *view.ivars().card.borrow_mut() = Some(card);
        view.setNeedsDisplay(true);

        view.setAlphaValue(0.0);
        animate(FADE_DURATION, || view.setAlphaValue(1.0));

        let prompt = Self { view };
        if takes_focus {
            prompt.focus();
        }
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
        match view.ivars().fields.borrow().first() {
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
/// Which keys a prompt answers: Return with its accept, Escape with its decline.
#[derive(Clone, Copy)]
struct Keys {
    accept: bool,
    decline: bool,
}

/// Where a card goes over its page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    /// Centred near the top, over a scrim that blocks the page.
    Modal,
    /// Centred near the top. The page keeps working.
    Top,
    /// In the page's top right corner. The page keeps working.
    Corner,
}

/// The card's width: `want`, narrowed to fit a small page.
fn fit(want: f64, over: &NSView) -> f64 {
    want.min(over.frame().size.width - 2.0 * space::S16)
        .max(240.0)
}

/// A prompt view, not yet placed, that tracks the pointer for its rows' hover.
fn new_view(
    mtm: MainThreadMarker,
    over: &NSView,
    modal: bool,
    keys: Keys,
    on_answer: OnAnswer,
) -> Retained<PromptView> {
    let this = PromptView::alloc(mtm).set_ivars(PromptIvars {
        modal,
        has_decline: keys.decline,
        has_accept: keys.accept,
        over: over.retain(),
        card: RefCell::new(None),
        buttons: RefCell::new(Vec::new()),
        field_boxes: RefCell::new(Vec::new()),
        fields: RefCell::new(Vec::new()),
        pressed: Cell::new(None),
        hovered: Cell::new(None),
        on_answer: RefCell::new(Some(on_answer)),
    });
    // SAFETY: initWithFrame: is NSView's designated initializer.
    let view: Retained<PromptView> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    view.setWantsLayer(true);
    let options = NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::ActiveInActiveApp
        | NSTrackingAreaOptions::InVisibleRect;
    let owner: &AnyObject = &view;
    // SAFETY: the owner is the view itself, which outlives its own tracking areas.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::ZERO,
            options,
            Some(owner),
            None,
        )
    };
    view.addTrackingArea(&area);
    view
}

fn place(view: &PromptView, card: &Surface, over: &NSView, at: At, card_size: NSSize) {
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
    let (x, sides) = if at == At::Corner {
        // Pinned to the right edge as the page resizes.
        (
            (area.size.width - card_size.width - space::S12).round(),
            NSAutoresizingMaskOptions::ViewMinXMargin,
        )
    } else {
        (((area.size.width - card_size.width) / 2.0).round(), left)
    };
    if at == At::Modal {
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
        view.setAutoresizingMask(sides | pin_top);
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
