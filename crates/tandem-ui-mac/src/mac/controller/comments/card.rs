//! The comment box: a small card under the element the human picked, with the
//! element's name, a field for their words, and Save and Cancel.
//!
//! It is the human's, so it is paper and ink. Return saves, Escape closes it and
//! leaves comment mode on, so the next click picks again.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSFocusRingType, NSTextField, NSView, NSWindowOrderingMode};
use objc2_foundation::NSString;

use super::CommentsDelegate;
use crate::mac::style::{color, font, label, ns_rect, set_text};
use crate::mac::views::{Fill, Outline, Surface};
use crate::model::layout::Rect;
use crate::model::page_comments::place::{BOX_HEIGHT, BOX_WIDTH};
use crate::tokens::{Color, Face, radius, space, text};

/// The words on the field before the human types.
const PLACEHOLDER: &str = "What should change here?";

/// The comment box's views.
pub(super) struct CommentBox {
    pub(super) host: Retained<Surface>,
    element: Retained<NSTextField>,
    well: Retained<Surface>,
    pub(super) field: Retained<NSTextField>,
    problem: Retained<NSTextField>,
    save: Retained<NSButton>,
    cancel: Retained<NSButton>,
}

/// A borderless button with words, tinted `tone`.
pub(super) fn word_button(
    mtm: MainThreadMarker,
    title: &str,
    target: &AnyObject,
    action: objc2::runtime::Sel,
    tone: Color,
) -> Retained<NSButton> {
    // SAFETY: the target implements the action, taking one object argument, and the
    // controller keeps it alive as long as the button.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            mtm,
        )
    };
    button.setBordered(false);
    button.setFont(Some(&font(mtm, text::SMALL, Face::Ui)));
    button.setContentTintColor(Some(&color(tone)));
    button
}

impl CommentBox {
    /// Builds the hidden box inside `root`, below `above`.
    pub(super) fn new(
        mtm: MainThreadMarker,
        delegate: &CommentsDelegate,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        let host = Surface::new(mtm, Fill::Sheet, radius::SHEET);
        host.set_shadow(true);
        // A `rule` hairline keeps the card's edge crisp on the page, as Glance's.
        host.set_outline(Some(Outline {
            color: Color::Rule,
            width: crate::tokens::HAIRLINE,
        }));
        host.setHidden(true);
        root.addSubview_positioned_relativeTo(&host, NSWindowOrderingMode::Below, Some(above));

        let element = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
        host.addSubview(&element);

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), ns_rect(Rect::default()));
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        field.setTextColor(Some(&color(Color::Ink)));
        field.setPlaceholderString(Some(&NSString::from_str(PLACEHOLDER)));
        field.setUsesSingleLineMode(true);
        if let Some(cell) = field.cell() {
            cell.setScrollable(true);
            cell.setWraps(false);
        }
        // SAFETY: the delegate lives as long as the window's comment views.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(delegate))) };
        // The field sits on a wash well, so it reads as the place to type.
        let well = Surface::new(mtm, Fill::Bar, radius::CONTROL);
        host.addSubview(&well);
        host.addSubview(&field);

        let problem = label(mtm, "", text::SMALL, Face::Ui, Color::Danger);
        host.addSubview(&problem);

        let target: &AnyObject = delegate;
        let save = word_button(mtm, "Save", target, sel!(saveComment:), Color::Ink);
        let cancel = word_button(mtm, "Cancel", target, sel!(cancelComment:), Color::Ink2);
        host.addSubview(&save);
        host.addSubview(&cancel);

        Self {
            host,
            element,
            well,
            field,
            problem,
            save,
            cancel,
        }
    }

    /// Shows the box at `frame`, naming `element`, with the field empty.
    pub(super) fn show(&self, frame: Rect, element: &str) {
        set_text(&self.element, element);
        set_text(&self.problem, "");
        self.field.setStringValue(&NSString::from_str(""));
        self.host.setFrame(ns_rect(frame));
        self.layout();
        self.host.setHidden(false);
    }

    /// A line under the field, such as why the comment was not saved.
    pub(super) fn say(&self, problem: &str) {
        set_text(&self.problem, problem);
    }

    pub(super) fn hide(&self) {
        self.host.setHidden(true);
    }

    fn layout(&self) {
        let pad = space::S12;
        let width = BOX_WIDTH - pad * 2.0;
        self.element
            .setFrame(ns_rect(Rect::new(pad, pad, width, 16.0)));
        self.well
            .setFrame(ns_rect(Rect::new(pad, pad + 20.0, width, 28.0)));
        self.field.setFrame(ns_rect(Rect::new(
            pad + 8.0,
            pad + 23.0,
            width - 16.0,
            22.0,
        )));
        self.problem
            .setFrame(ns_rect(Rect::new(pad, pad + 50.0, width, 16.0)));
        let y = BOX_HEIGHT - pad - 22.0;
        self.save
            .setFrame(ns_rect(Rect::new(BOX_WIDTH - pad - 48.0, y, 48.0, 22.0)));
        self.cancel.setFrame(ns_rect(Rect::new(
            BOX_WIDTH - pad - 48.0 - space::S8 - 56.0,
            y,
            56.0,
            22.0,
        )));
    }
}
