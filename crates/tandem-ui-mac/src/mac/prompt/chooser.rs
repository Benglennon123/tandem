//! The chooser card: a site asks the human to pick one of a few rows, such as an
//! account to sign in with.
//!
//! The provider's icon and the title sit at the top, a close button in the corner.
//! Each account is a row with its round picture, its name and its email. Rows are
//! clear until the pointer is over one. With one account, a filled button continues
//! with it. A quiet line at the foot says what the site will get.

use std::sync::Arc;

use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSImage, NSImageScaling, NSImageView, NSView};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize};

use super::super::style::{center_text, label, symbol_view, text_width};
use super::super::views::{Fill, Outline, Surface};
use super::{Button, Choice, Look, MAX_MESSAGE, PromptRow, PromptView, wrapping};
use crate::tokens::sign_in::{AVATAR, BUTTON, CLOSE, ICON, ROW};
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, space, text};

/// What a chooser says and offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChooserSpec {
    /// The icon beside the title, such as the identity provider's, as image bytes.
    pub icon: Option<Arc<[u8]>>,
    /// One line in the title style, such as "Sign in to example.com".
    pub title: String,
    /// The line under the title, such as "with google.com". May be empty.
    pub subtitle: String,
    /// The rows to choose from.
    pub rows: Vec<PromptRow>,
    /// A filled button under the rows, such as "Continue as Ada". `None` for none.
    pub primary: Option<String>,
    /// A quiet line at the foot, such as what the site will get. May be empty.
    pub note: String,
    /// Blocks the page with a scrim until answered. Otherwise the card waits in the
    /// page's top right corner.
    pub modal: bool,
    /// Takes keyboard focus when shown.
    pub takes_focus: bool,
}

/// An image view of `bytes`, or `None` if they are no image.
fn image_view(mtm: MainThreadMarker, bytes: &[u8], side: f64) -> Option<Retained<NSImageView>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side));
    let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view.setImage(Some(&image));
    Some(view)
}

/// A row's round picture: the account's, its first letter, or a plus for "more".
fn avatar(mtm: MainThreadMarker, row: &PromptRow) -> Retained<NSView> {
    let side = NSSize::new(AVATAR, AVATAR);
    let picture = row
        .picture
        .as_deref()
        .and_then(|bytes| image_view(mtm, bytes, AVATAR));
    if let Some(picture) = picture {
        picture.setWantsLayer(true);
        if let Some(layer) = picture.layer() {
            layer.setCornerRadius(AVATAR / 2.0);
            layer.setMasksToBounds(true);
        }
        return Retained::into_super(Retained::into_super(picture));
    }
    let disc = Surface::new(mtm, Fill::Badge, AVATAR / 2.0);
    disc.setFrameSize(side);
    if row.more {
        let plus = symbol_view(mtm, "plus", 12.0, Weight::Medium, Color::Ink2);
        plus.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), side));
        disc.addSubview(&plus);
    } else {
        let first = row
            .name
            .chars()
            .next()
            .map(String::from)
            .unwrap_or_default();
        let letter = label(mtm, &first.to_uppercase(), text::BODY, Face::Ui, Color::Ink);
        center_text(&letter);
        let h = letter.intrinsicContentSize().height.ceil();
        letter.setFrame(NSRect::new(
            NSPoint::new(0.0, ((AVATAR - h) / 2.0).round()),
            NSSize::new(AVATAR, h),
        ));
        disc.addSubview(&letter);
    }
    Retained::into_super(disc)
}

/// One row, `width` wide: its picture, then its name over its detail.
fn row_view(mtm: MainThreadMarker, row: &PromptRow, width: f64) -> Retained<NSView> {
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, ROW)),
    );
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setCornerRadius(radius::ROW);
    }
    let inset = space::S12;
    let picture = avatar(mtm, row);
    picture.setFrameOrigin(NSPoint::new(inset, ((ROW - AVATAR) / 2.0).round()));
    view.addSubview(&picture);

    let words = inset + AVATAR + space::S12;
    let words_width = width - words - inset;
    let name_style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    // "Use another account" reads as a way on, not an account: quieter, one line.
    let (name_style, name_tint) = if row.more {
        (text::BODY, Color::Ink2)
    } else {
        (name_style, Color::Ink)
    };
    let name = label(mtm, &row.name, name_style, Face::Ui, name_tint);
    view.addSubview(&name);
    // A plain view is not flipped, so lay out up from its bottom edge.
    if row.detail.is_empty() {
        let y = ((ROW - name_style.line) / 2.0).round();
        name.setFrame(NSRect::new(
            NSPoint::new(words, y),
            NSSize::new(words_width, name_style.line),
        ));
    } else {
        let block = name_style.line + text::SMALL.line;
        let bottom = ((ROW - block) / 2.0).round();
        let detail = label(mtm, &row.detail, text::SMALL, Face::Ui, Color::Ink2);
        detail.setFrame(NSRect::new(
            NSPoint::new(words, bottom),
            NSSize::new(words_width, text::SMALL.line),
        ));
        view.addSubview(&detail);
        name.setFrame(NSRect::new(
            NSPoint::new(words, bottom + text::SMALL.line),
            NSSize::new(words_width, name_style.line),
        ));
    }
    view
}

/// The close button: a quiet cross, wash under the pointer.
fn close_button(mtm: MainThreadMarker) -> Retained<NSView> {
    let side = NSSize::new(CLOSE, CLOSE);
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), side),
    );
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setCornerRadius(radius::CONTROL);
    }
    let cross = symbol_view(mtm, "xmark", 11.0, Weight::Medium, Color::Ink2);
    cross.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), side));
    view.addSubview(&cross);
    view
}

/// The filled button, `width` wide.
fn primary_button(mtm: MainThreadMarker, title: &str, width: f64) -> Retained<NSView> {
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, BUTTON)),
    );
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setCornerRadius(radius::CONTROL);
    }
    let style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    // Your answer is your action, so it is ink, never the accent.
    let name = label(mtm, title, style, Face::Ui, Color::Sheet);
    center_text(&name);
    let h = name.intrinsicContentSize().height.ceil();
    let w = text_width(&name).min(width);
    name.setFrame(NSRect::new(
        NSPoint::new(((width - w) / 2.0).round(), ((BUTTON - h) / 2.0).round()),
        NSSize::new(w, h),
    ));
    view.addSubview(&name);
    view
}

/// Builds the chooser card and returns it with its height.
pub(super) fn build(
    mtm: MainThreadMarker,
    view: &PromptView,
    spec: &ChooserSpec,
    width: f64,
) -> (Retained<Surface>, f64) {
    let card = Surface::new(mtm, Fill::Sheet, radius::SHEET);
    card.set_shadow(true);
    // Clear of a dark page, as the password save card is.
    card.set_outline(Some(Outline {
        color: Color::Rule,
        width: HAIRLINE,
    }));
    view.addSubview(&card);
    let push = |button: Retained<NSView>, choice, look| {
        view.ivars().buttons.borrow_mut().push(Button {
            view: button,
            choice,
            look,
        });
    };

    let pad = space::S24;
    let mut y = space::S16 + space::S4;
    let close = close_button(mtm);
    close.setFrameOrigin(NSPoint::new(width - space::S12 - CLOSE, space::S12));
    card.addSubview(&close);
    push(close, Choice::Decline, Look::Quiet);

    // The icon, then the words, which stop short of the close button.
    let mut words = pad;
    if let Some(icon) = spec
        .icon
        .as_deref()
        .and_then(|bytes| image_view(mtm, bytes, ICON))
    {
        icon.setFrameOrigin(NSPoint::new(pad, y));
        card.addSubview(&icon);
        words += ICON + space::S12;
    }
    let words_width = width - words - space::S12 - CLOSE - space::S4;
    let (title, h) = wrapping(
        mtm,
        &spec.title,
        text::TITLE,
        Color::Ink,
        words_width,
        MAX_MESSAGE,
    );
    title.setFrame(NSRect::new(
        NSPoint::new(words, y),
        NSSize::new(words_width, h),
    ));
    card.addSubview(&title);
    y += h;
    if !spec.subtitle.is_empty() {
        let subtitle = label(mtm, &spec.subtitle, text::SMALL, Face::Ui, Color::Ink2);
        subtitle.setFrame(NSRect::new(
            NSPoint::new(words, y),
            NSSize::new(words_width, text::SMALL.line),
        ));
        card.addSubview(&subtitle);
        y += text::SMALL.line;
    }

    // Rows reach closer to the edge than the words, so their text lines up with the
    // title and their hover fill has room around it.
    y += space::S12;
    let row_x = pad - space::S12;
    let row_width = width - 2.0 * row_x;
    for (i, row) in spec.rows.iter().enumerate() {
        let row = row_view(mtm, row, row_width);
        row.setFrameOrigin(NSPoint::new(row_x, y));
        card.addSubview(&row);
        push(row, Choice::Row(i), Look::Quiet);
        y += ROW;
    }

    let inner = width - 2.0 * pad;
    if let Some(primary) = &spec.primary {
        y += space::S12;
        let button = primary_button(mtm, primary, inner);
        button.setFrameOrigin(NSPoint::new(pad, y));
        card.addSubview(&button);
        push(button, Choice::Accept, Look::Ink);
        y += BUTTON;
    }

    if !spec.note.is_empty() {
        y += space::S12;
        let (note, h) = wrapping(
            mtm,
            &spec.note,
            text::SMALL,
            Color::Ink2,
            inner,
            MAX_MESSAGE,
        );
        note.setFrame(NSRect::new(NSPoint::new(pad, y), NSSize::new(inner, h)));
        card.addSubview(&note);
        y += h;
    }
    y += space::S16 + space::S4;
    (card, y)
}
