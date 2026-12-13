//! The card inside a prompt: agent line, title, message, field and buttons.

use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSFocusRingType, NSImage, NSImageScaling, NSImageView, NSLineBreakMode, NSSecureTextField,
    NSTextField, NSTextView, NSView,
};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize, NSString};

use super::super::style::{center_text, color, font, label, text_width};
use super::super::views::{Fill, Outline, Surface};
use super::{
    Button, CONTROL_HEIGHT, Choice, MAX_CODE, MAX_MESSAGE, MIN_BUTTON, PromptField, PromptRow,
    PromptSite, PromptSpec, PromptView,
};
use crate::tokens::passwords::{ICON, TILE};
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, space, text};

/// A label that wraps onto as many lines as it needs, up to `max_height`.
pub(crate) fn wrapping(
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

/// A plain or secure field for one prompt field.
fn text_field(mtm: MainThreadMarker, spec: &PromptField) -> Retained<NSTextField> {
    let initial = NSString::from_str(&spec.initial);
    let field = if spec.secret {
        // A secure field shows dots and keeps its text off the pasteboard.
        // SAFETY: initWithFrame: is NSView's designated initializer.
        let secure: Retained<NSSecureTextField> =
            unsafe { msg_send![NSSecureTextField::alloc(mtm), initWithFrame: NSRect::ZERO] };
        secure.setStringValue(&initial);
        Retained::into_super(secure)
    } else {
        NSTextField::textFieldWithString(&initial, mtm)
    };
    if !spec.placeholder.is_empty() {
        field.setPlaceholderString(Some(&NSString::from_str(&spec.placeholder)));
    }
    field
}

/// A box of code in mono that you can select and scroll, as tall as the code up to
/// [`MAX_CODE`].
fn code_view(mtm: MainThreadMarker, code: &str, width: f64) -> Retained<NSView> {
    let inset = space::S8;
    #[allow(clippy::cast_precision_loss)]
    let lines = code.lines().count().max(1) as f64;
    let height = (lines * text::SMALL.line + 2.0 * inset).min(MAX_CODE);
    let code_box = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
    );
    code_box.setWantsLayer(true);
    if let Some(layer) = code_box.layer() {
        layer.setCornerRadius(radius::CONTROL);
    }
    let scroll = NSTextView::scrollableTextView(mtm);
    scroll.setFrame(NSRect::new(
        NSPoint::new(inset, inset),
        NSSize::new(width - 2.0 * inset, height - 2.0 * inset),
    ));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    if let Some(Ok(text_view)) = scroll.documentView().map(|v| v.downcast::<NSTextView>()) {
        text_view.setEditable(false);
        text_view.setSelectable(true);
        text_view.setDrawsBackground(false);
        text_view.setFont(Some(&font(mtm, text::SMALL, Face::Mono)));
        text_view.setTextColor(Some(&color(Color::Ink)));
        text_view.setString(&NSString::from_str(code));
    }
    code_box.addSubview(&scroll);
    code_box
}

/// A site's icon, or its letter, on a small tile.
pub(crate) fn site_tile(mtm: MainThreadMarker, site: &PromptSite) -> Retained<Surface> {
    let tile = Surface::new(mtm, Fill::Badge, radius::CONTROL);
    let size = |side| NSSize::new(side, side);
    tile.setFrameSize(size(TILE));
    let image = site.icon.as_ref().and_then(|bytes| {
        let data = NSData::with_bytes(bytes);
        NSImage::initWithData(NSImage::alloc(), &data)
    });
    if let Some(image) = image {
        let inset = (TILE - ICON) / 2.0;
        let frame = NSRect::new(NSPoint::new(inset, inset), size(ICON));
        let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
        view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        view.setImage(Some(&image));
        tile.addSubview(&view);
    } else {
        let letter = label(mtm, &site.letter, text::BODY, Face::Ui, Color::Ink);
        center_text(&letter);
        let h = letter.intrinsicContentSize().height.ceil();
        letter.setFrame(NSRect::new(
            NSPoint::new(0.0, ((TILE - h) / 2.0).round()),
            NSSize::new(TILE, h),
        ));
        tile.addSubview(&letter);
    }
    tile
}

/// A row to choose, as wide as the card's text: its name over its detail. Returns it
/// with its height.
fn row_view(mtm: MainThreadMarker, row: &PromptRow, width: f64) -> (Retained<NSView>, f64) {
    let pad = space::S12;
    let name_style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let mut height = space::S8 + name_style.line + space::S8;
    if !row.detail.is_empty() {
        height += text::SMALL.line;
    }
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
    );
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setCornerRadius(radius::CONTROL);
    }
    // A plain view is not flipped, so lay out down from its top edge.
    let mut top = height - space::S8;
    let name = label(mtm, &row.name, name_style, Face::Ui, Color::Ink);
    top -= name_style.line;
    name.setFrame(NSRect::new(
        NSPoint::new(pad, top),
        NSSize::new(width - 2.0 * pad, name_style.line),
    ));
    view.addSubview(&name);
    if !row.detail.is_empty() {
        let detail = label(mtm, &row.detail, text::SMALL, Face::Ui, Color::Ink2);
        top -= text::SMALL.line;
        detail.setFrame(NSRect::new(
            NSPoint::new(pad, top),
            NSSize::new(width - 2.0 * pad, text::SMALL.line),
        ));
        view.addSubview(&detail);
    }
    (view, height)
}

/// Builds the card and returns it with its height.
pub(super) fn build_card(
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
    // Beside a site's tile, the words start after it.
    let mut words = pad;
    if let Some(site) = &spec.site {
        card.set_outline(Some(Outline {
            color: Color::Rule,
            width: HAIRLINE,
        }));
        let tile = site_tile(mtm, site);
        tile.setFrameOrigin(NSPoint::new(pad, pad));
        card.addSubview(&tile);
        words += TILE + space::S12;
    }
    let words_width = width - pad - words;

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
        words_width,
        MAX_MESSAGE,
    );
    title.setFrame(NSRect::new(
        NSPoint::new(words, y),
        NSSize::new(words_width, h),
    ));
    card.addSubview(&title);
    y += h;

    if !spec.message.is_empty() {
        y += space::S8;
        let (message, h) = wrapping(
            mtm,
            &spec.message,
            text::BODY,
            Color::Ink2,
            words_width,
            MAX_MESSAGE,
        );
        message.setFrame(NSRect::new(
            NSPoint::new(words, y),
            NSSize::new(words_width, h),
        ));
        card.addSubview(&message);
        y += h;
    }

    if let Some(code) = spec.code.as_deref().filter(|c| !c.is_empty()) {
        y += space::S16;
        let code_box = code_view(mtm, code, inner);
        code_box.setFrameOrigin(NSPoint::new(pad, y));
        y += code_box.frame().size.height;
        card.addSubview(&code_box);
        // It takes the fields' wash, and follows the appearance with them.
        view.ivars().field_boxes.borrow_mut().push(code_box);
    }

    let mut previous: Option<Retained<NSTextField>> = None;
    for (i, spec_field) in spec.fields.iter().enumerate() {
        y += if i == 0 { space::S16 } else { space::S8 };
        let field_box = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(pad, y), NSSize::new(inner, CONTROL_HEIGHT)),
        );
        field_box.setWantsLayer(true);
        if let Some(layer) = field_box.layer() {
            layer.setCornerRadius(radius::CONTROL);
        }
        let field = text_field(mtm, spec_field);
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
        // Tab moves to the next field.
        if let Some(previous) = &previous {
            // SAFETY: both fields live in this card, which outlives the key loop.
            unsafe { previous.setNextKeyView(Some(&field)) };
        }
        previous = Some(field.clone());
        view.ivars().fields.borrow_mut().push(field);
        view.ivars().field_boxes.borrow_mut().push(field_box);
        y += CONTROL_HEIGHT;
    }

    // Each row is an answer. Choosing one is your action, so rows stay in ink.
    for (i, row) in spec.rows.iter().enumerate() {
        y += if i == 0 { space::S16 } else { space::S8 };
        let (view_row, h) = row_view(mtm, row, inner);
        view_row.setFrameOrigin(NSPoint::new(pad, y));
        card.addSubview(&view_row);
        view.ivars().buttons.borrow_mut().push(Button {
            view: view_row,
            choice: Choice::Row(i),
        });
        y += h;
    }

    y += space::S24;
    let button_style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let mut right = width - pad;
    // From the right: accept, then the quieter accept, then decline.
    let accept = (!spec.accept.is_empty()).then_some((spec.accept.as_str(), Choice::Accept));
    let choices = accept
        .into_iter()
        .chain(spec.also.as_deref().map(|a| (a, Choice::Also)))
        .chain(spec.decline.as_deref().map(|d| (d, Choice::Decline)));
    for (title, choice) in choices {
        // Your answer is your action, so the buttons are ink, never the accent.
        let tint = if choice.accepted() {
            Color::Sheet
        } else {
            Color::Ink
        };
        let name = label(mtm, title, button_style, Face::Ui, tint);
        let w = (text_width(&name) + 2.0 * space::S16).max(MIN_BUTTON);
        // Beside a site, the lasting answer sits apart from the two for now.
        let apart = choice == Choice::Also && spec.site.is_some();
        let x = if apart { pad } else { right - w };
        let button = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(x, y), NSSize::new(w, CONTROL_HEIGHT)),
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
        center_text(&name);
        button.addSubview(&name);
        card.addSubview(&button);
        view.ivars().buttons.borrow_mut().push(Button {
            view: button,
            choice,
        });
        if !apart {
            right -= w + space::S8;
        }
    }
    y += CONTROL_HEIGHT + pad;
    (card, y)
}
