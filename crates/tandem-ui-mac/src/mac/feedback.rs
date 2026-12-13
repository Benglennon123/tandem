//! The Send feedback window: a message box, an optional email and a Send button.
//!
//! Help > Send feedback and the Privacy pane open it. Nothing leaves the Mac until
//! Send is pressed. `tandem-telemetry`'s `feedback` module checks the text and
//! sends it off the main thread. What each step shows is in `model::feedback`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSEventModifierFlags, NSScrollView,
    NSTextField, NSTextView, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_telemetry::feedback::{self, AppInfo, Destination, Feedback};

use super::main_queue;
use super::settings::{Bound, CONTROL_HEIGHT, paragraph, push_button};
use super::style::{color, font, label};
use super::updater::{app_build, app_version};
use crate::model::feedback::{
    EMAIL_LABEL, EMAIL_PLACEHOLDER, MESSAGE_PLACEHOLDER, PRIVACY, Phase, TITLE, Tone,
};
use crate::tokens::feedback::{BUTTON_WIDTH, MESSAGE_HEIGHT};
use crate::tokens::{Color, Face, prompt, radius, space, text};

/// A label line's height.
const LINE: f64 = 18.0;
/// The privacy note's height: two lines of `small`.
const NOTE_HEIGHT: f64 = 32.0;

thread_local! {
    /// The one feedback window, kept while the app runs once opened.
    static OPEN: RefCell<Option<Rc<FeedbackForm>>> = const { RefCell::new(None) };
}

/// Opens the feedback window, or brings it forward.
pub fn show_feedback(mtm: MainThreadMarker) {
    let form = OPEN.with(|open| {
        open.borrow_mut()
            .get_or_insert_with(|| FeedbackForm::new(mtm, feedback::destination()))
            .clone()
    });
    form.reopen();
    form.window.center();
    form.window.makeKeyAndOrderFront(None);
    form.window.makeFirstResponder(Some(&form.message));
}

/// The window and its controls.
pub struct FeedbackForm {
    window: Retained<NSWindow>,
    message: Retained<NSTextView>,
    email: Retained<NSTextField>,
    status: Retained<NSTextField>,
    send: Retained<NSButton>,
    close: Retained<NSButton>,
    destination: Option<Destination>,
    phase: Cell<Phase>,
    /// The buttons' targets, kept as long as the buttons.
    _actions: RefCell<Vec<Bound>>,
}

impl FeedbackForm {
    /// Builds the window, not yet shown. `destination` is `None` in a build that
    /// cannot send, and the form says so.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, destination: Option<Destination>) -> Rc<Self> {
        let pad = space::S24;
        let width = prompt::WIDTH;
        let inner = width - 2.0 * pad;
        // Top-down offsets, turned into AppKit's bottom-up frames by `at`.
        let message_top = pad + LINE + space::S8;
        let email_label_top = message_top + MESSAGE_HEIGHT + space::S16;
        let email_top = email_label_top + LINE + space::S8;
        let note_top = email_top + CONTROL_HEIGHT + space::S12;
        let status_top = note_top + NOTE_HEIGHT + space::S8;
        let buttons_top = status_top + LINE + space::S16;
        let height = buttons_top + CONTROL_HEIGHT + pad;
        let at = |left: f64, top: f64, w: f64, h: f64| {
            NSRect::new(NSPoint::new(left, height - top - h), NSSize::new(w, h))
        };

        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::FullSizeContentView;
        // SAFETY: a plain window from AppKit's designated initializer.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the form keeps its own strong reference, so AppKit must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(TITLE));
        window.setTitlebarAppearsTransparent(true);
        window.setBackgroundColor(Some(&color(Color::Paper)));

        let content = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        // The title bar is see-through, so the content draws the paper under it too.
        let paper = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        paper.setFrame(content.bounds());
        paper.setDrawsBackground(true);
        paper.setBackgroundColor(Some(&color(Color::Paper)));
        content.addSubview(&paper);

        let prompt_line = label(mtm, MESSAGE_PLACEHOLDER, text::BODY, Face::Ui, Color::Ink);
        prompt_line.setFrame(at(pad, pad, inner, LINE));
        content.addSubview(&prompt_line);

        let scroll = NSTextView::scrollableTextView(mtm);
        scroll.setFrame(at(pad, message_top, inner, MESSAGE_HEIGHT));
        // The scroller's strip shares the box's wash.
        scroll.setDrawsBackground(true);
        scroll.setBackgroundColor(&color(Color::Wash));
        scroll.setWantsLayer(true);
        if let Some(layer) = scroll.layer() {
            layer.setCornerRadius(radius::ROW);
            layer.setMasksToBounds(true);
        }
        let message = message_view(mtm, &scroll);
        content.addSubview(&scroll);

        let email_label = label(mtm, EMAIL_LABEL, text::SMALL, Face::Ui, Color::Ink2);
        email_label.setFrame(at(pad, email_label_top, inner, LINE));
        content.addSubview(&email_label);

        let email = NSTextField::textFieldWithString(&NSString::from_str(""), mtm);
        email.setPlaceholderString(Some(&NSString::from_str(EMAIL_PLACEHOLDER)));
        email.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        email.setFrame(at(pad, email_top, inner, CONTROL_HEIGHT));
        content.addSubview(&email);

        let note = paragraph(mtm, PRIVACY, text::SMALL, Color::Ink2);
        note.setFrame(at(pad, note_top, inner, NOTE_HEIGHT));
        content.addSubview(&note);

        let status = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
        status.setFrame(at(pad, status_top, inner, LINE));
        content.addSubview(&status);

        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let w = weak.clone();
            let (send, send_action) = push_button(mtm, "Send", move || {
                if let Some(form) = w.upgrade() {
                    form.press_send();
                }
            });
            let w = weak.clone();
            let (close, close_action) = push_button(mtm, Phase::Writing.close_title(), move || {
                if let Some(form) = w.upgrade() {
                    form.window.orderOut(None);
                }
            });
            // Return makes a new line in the message, so Command-Return sends.
            send.setKeyEquivalent(&NSString::from_str("\r"));
            send.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
            close.setKeyEquivalent(&NSString::from_str("\u{1b}"));
            let right = width - pad;
            send.setFrame(at(
                right - BUTTON_WIDTH,
                buttons_top,
                BUTTON_WIDTH,
                CONTROL_HEIGHT,
            ));
            close.setFrame(at(
                right - 2.0 * BUTTON_WIDTH - space::S8,
                buttons_top,
                BUTTON_WIDTH,
                CONTROL_HEIGHT,
            ));
            content.addSubview(&close);
            content.addSubview(&send);
            Self {
                window: window.clone(),
                message,
                email,
                status,
                send,
                close,
                destination,
                phase: Cell::new(Phase::Writing),
                _actions: RefCell::new(vec![send_action, close_action]),
            }
        });
        window.setContentView(Some(&content));
        this.set_phase(Phase::Writing.reopened(this.destination.is_some()));
        this
    }

    /// The window, for a picture of it.
    #[must_use]
    pub fn window(&self) -> &NSWindow {
        &self.window
    }

    /// Fills the fields and shows `phase`, for a picture of it.
    pub fn show_demo(&self, message: &str, email: &str, phase: Phase) {
        self.message.setString(&NSString::from_str(message));
        self.email.setStringValue(&NSString::from_str(email));
        self.set_phase(phase);
    }

    /// Starts fresh after a message went, or says again that this build can't send.
    fn reopen(&self) {
        let next = self.phase.get().reopened(self.destination.is_some());
        if self.phase.get() == Phase::Sent {
            self.message.setString(&NSString::from_str(""));
            self.email.setStringValue(&NSString::from_str(""));
        }
        self.set_phase(next);
    }

    fn set_phase(&self, phase: Phase) {
        self.phase.set(phase);
        let (line, tone) = phase.status().unwrap_or(("", Tone::Quiet));
        self.say(line, tone);
        self.send.setEnabled(phase.can_send());
        self.message.setEditable(phase.editable());
        self.email.setEditable(phase.editable());
        self.email.setEnabled(phase.editable());
        self.close
            .setTitle(&NSString::from_str(phase.close_title()));
    }

    fn say(&self, line: &str, tone: Tone) {
        self.status.setStringValue(&NSString::from_str(line));
        let tint = match tone {
            Tone::Quiet => Color::Ink2,
            Tone::Problem => Color::Danger,
        };
        self.status.setTextColor(Some(&color(tint)));
    }

    fn press_send(self: &Rc<Self>) {
        let Some(to) = self
            .destination
            .clone()
            .filter(|_| self.phase.get().can_send())
        else {
            return;
        };
        let typed = self.message.string().to_string();
        let email = self.email.stringValue().to_string();
        let feedback = match Feedback::new(&typed, &email) {
            Ok(f) => f,
            Err(invalid) => {
                self.say(invalid.line(), Tone::Problem);
                return;
            }
        };
        self.set_phase(Phase::Sending);
        let app = AppInfo::with_os(app_version(), app_build());
        let weak = Rc::downgrade(self);
        main_queue::spawn(
            "tandem-feedback",
            move || feedback::send(&to, &feedback, &app).map_err(|e| e.to_string()),
            move |result| {
                let Some(form) = weak.upgrade() else { return };
                match result {
                    Ok(()) => form.set_phase(Phase::Sent),
                    Err(error) => {
                        tracing::warn!(%error, "feedback was not sent");
                        form.set_phase(Phase::Failed);
                    }
                }
            },
        );
    }
}

/// Styles the text view inside `scroll`: body text in ink on `wash`.
fn message_view(mtm: MainThreadMarker, scroll: &NSScrollView) -> Retained<NSTextView> {
    let view = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .unwrap_or_else(|| {
            let view = NSTextView::new(mtm);
            scroll.setDocumentView(Some(&view));
            view
        });
    // The view was made before the scroll view had its size, so it takes it now.
    let size = scroll.contentSize();
    view.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
    view.setMinSize(size);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
    view.setTextColor(Some(&color(Color::Ink)));
    view.setBackgroundColor(&color(Color::Wash));
    view.setDrawsBackground(true);
    view.setRichText(false);
    view.setAllowsUndo(true);
    view.setTextContainerInset(NSSize::new(space::S8, space::S8));
    view
}
