//! A pane's body as cards of settings, one row per setting.
//!
//! A row has a name on the left, at most one short hint under it, and its
//! controls on the right: a switch, a pop-up menu, a button or a quiet word. A
//! row may also hold a view under its name that runs the card wide, such as a
//! field or a row of picture tiles. Cards sit on `wash` with the card radius,
//! rows split by `rule` hairlines, under an optional `caption` header in `ink-3`.
//! A pane builds a [`Form`] once, keeps the [`Row`]s it changes, and calls
//! [`Form::layout`] after any change that may move them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSControlSize, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton, NSSwitch,
    NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_settings::{Choice, index_of};

use super::{BODY_WIDTH, Cx, Flipped};
use crate::mac::style::{font, set_text};
use crate::mac::views::{Fill, Surface};
use crate::tokens::{Color, Face, HAIRLINE, radius, space, text};

/// Space between a card's edge and what sits in it, left and right.
const INSET: f64 = space::S16;
/// Space above and below a row's name and controls.
const PAD: f64 = space::S12;
/// The least height of a row.
const MIN_ROW: f64 = 44.0;
/// The least width of a pop-up menu, so menus in one card line up.
const MENU_MIN: f64 = 160.0;
/// The width a row's text gets at least, however wide its controls.
const TEXT_MIN: f64 = 120.0;
/// The width of what runs a card wide under a row's name.
pub(super) const INNER_WIDTH: f64 = BODY_WIDTH - 2.0 * INSET;

/// One part of a form, top to bottom.
enum Block {
    /// A `caption` header over the card under it.
    Caption(Retained<NSTextField>),
    /// A card of rows.
    Card {
        surface: Retained<Surface>,
        rows: Vec<Rc<Row>>,
        /// The hairlines between rows, one per row after the first, made as needed.
        rules: Vec<Retained<Surface>>,
    },
    /// A `small` line under a card.
    Note(Retained<NSTextField>),
    /// A view of its own height, the body wide, such as a list.
    View(Retained<NSView>),
}

/// A pane's body: captions, cards and notes, stacked.
pub(super) struct Form {
    mtm: MainThreadMarker,
    view: Retained<Flipped>,
    blocks: RefCell<Vec<Block>>,
}

impl Form {
    /// An empty form.
    pub(super) fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            view: Flipped::new(mtm),
            blocks: RefCell::new(Vec::new()),
        }
    }

    /// The view that holds it, its frame height the form's height.
    pub(super) fn view(&self) -> &Flipped {
        &self.view
    }

    /// Adds a header over the next card.
    pub(super) fn caption(&self, cx: &Cx, s: &str) {
        let field = cx.label(s, text::CAPTION, Color::Ink3);
        self.view.addSubview(&field);
        self.blocks.borrow_mut().push(Block::Caption(field));
    }

    /// Starts a new card. The rows added after it go in it.
    pub(super) fn card(&self) {
        let surface = Surface::new(self.mtm, Fill::Bar, radius::ROW);
        self.view.addSubview(&surface);
        self.blocks.borrow_mut().push(Block::Card {
            surface,
            rows: Vec::new(),
            rules: Vec::new(),
        });
    }

    /// Adds a row named `title` to the card started last, or to a new one.
    pub(super) fn row(&self, cx: &Cx, title: &str) -> Rc<Row> {
        if !matches!(self.blocks.borrow().last(), Some(Block::Card { .. })) {
            self.card();
        }
        let row = Rc::new(Row {
            parent: self.view.clone(),
            title: cx.paragraph(title, text::BODY, Color::Ink),
            hint: cx.paragraph("", text::SMALL, Color::Ink2),
            controls: RefCell::new(Vec::new()),
            below: RefCell::new(None),
            hidden: Cell::new(false),
        });
        row.hint.setHidden(true);
        self.view.addSubview(&row.title);
        self.view.addSubview(&row.hint);
        if let Some(Block::Card { rows, .. }) = self.blocks.borrow_mut().last_mut() {
            rows.push(Rc::clone(&row));
        }
        row
    }

    /// Adds a `small` line under the card above. Empty, it takes no room.
    pub(super) fn note(&self, cx: &Cx, s: &str) -> Retained<NSTextField> {
        let field = cx.paragraph(s, text::SMALL, Color::Ink2);
        self.view.addSubview(&field);
        self.blocks.borrow_mut().push(Block::Note(field.clone()));
        field
    }

    /// Adds a view the body wide, at the height its frame has when laid out.
    pub(super) fn block(&self, view: &NSView) {
        self.view.addSubview(view);
        self.blocks.borrow_mut().push(Block::View(view.retain()));
    }

    /// Places every block and sets the form's height.
    pub(super) fn layout(&self) {
        let mut y = 0.0;
        let mut first = true;
        let mut after_caption = false;
        let mut blocks = self.blocks.borrow_mut();
        for block in blocks.iter_mut() {
            match block {
                Block::Caption(field) => {
                    if !first {
                        y += space::S24;
                    }
                    field.setFrame(NSRect::new(
                        NSPoint::new(space::S4, y),
                        NSSize::new(BODY_WIDTH - space::S4, text::CAPTION.line),
                    ));
                    y += text::CAPTION.line + space::S8;
                    after_caption = true;
                    first = false;
                }
                Block::Card {
                    surface,
                    rows,
                    rules,
                } => {
                    let shown: Vec<_> = rows.iter().filter(|r| !r.hidden.get()).collect();
                    surface.setHidden(shown.is_empty());
                    for rule in rules.iter() {
                        rule.setHidden(true);
                    }
                    if shown.is_empty() {
                        continue;
                    }
                    if !first && !after_caption {
                        y += space::S16;
                    }
                    let top = y;
                    for (i, row) in shown.iter().enumerate() {
                        if i > 0 {
                            if rules.len() < i {
                                let rule = Surface::new(self.mtm, Fill::Separator, 0.0);
                                self.view.addSubview(&rule);
                                rules.push(rule);
                            }
                            let rule = &rules[i - 1];
                            rule.setHidden(false);
                            rule.setFrame(NSRect::new(
                                NSPoint::new(INSET, y),
                                NSSize::new(BODY_WIDTH - 2.0 * INSET, HAIRLINE),
                            ));
                        }
                        y += row.place(y);
                    }
                    surface.setFrame(NSRect::new(
                        NSPoint::new(0.0, top),
                        NSSize::new(BODY_WIDTH, y - top),
                    ));
                    after_caption = false;
                    first = false;
                }
                Block::Note(field) => {
                    let empty = field.stringValue().length() == 0;
                    field.setHidden(empty);
                    if empty {
                        continue;
                    }
                    y += space::S8;
                    let h = height(field, BODY_WIDTH - 2.0 * INSET);
                    field.setFrame(NSRect::new(
                        NSPoint::new(INSET, y),
                        NSSize::new(BODY_WIDTH - 2.0 * INSET, h),
                    ));
                    y += h;
                    after_caption = false;
                    first = false;
                }
                Block::View(view) => {
                    if view.isHidden() {
                        continue;
                    }
                    if !first && !after_caption {
                        y += space::S16;
                    }
                    let h = view.frame().size.height;
                    view.setFrame(NSRect::new(
                        NSPoint::new(0.0, y),
                        NSSize::new(BODY_WIDTH, h),
                    ));
                    y += h;
                    after_caption = false;
                    first = false;
                }
            }
        }
        self.view.set_height(y);
    }
}

/// One setting in a card.
pub(super) struct Row {
    parent: Retained<Flipped>,
    title: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    /// On the right, left to right.
    controls: RefCell<Vec<Retained<NSView>>>,
    /// Under the name, the card wide.
    below: RefCell<Option<Retained<NSView>>>,
    hidden: Cell<bool>,
}

impl Row {
    /// Adds a control on the right, after any already there.
    pub(super) fn control(&self, view: &NSView) {
        self.parent.addSubview(view);
        self.controls.borrow_mut().push(view.retain());
        view.setHidden(self.hidden.get());
    }

    /// Puts a view under the name, the card wide. Its frame height is its height.
    pub(super) fn below(&self, view: &NSView) {
        self.parent.addSubview(view);
        *self.below.borrow_mut() = Some(view.retain());
    }

    /// Sets the name.
    pub(super) fn set_title(&self, s: &str) {
        set_text(&self.title, s);
    }

    /// Sets the hint under the name. Empty hides it.
    pub(super) fn set_hint(&self, s: &str) {
        set_text(&self.hint, s);
        self.hint.setHidden(self.hidden.get() || s.is_empty());
    }

    /// Sets the hint's color, such as `danger` for a problem.
    pub(super) fn set_hint_tint(&self, tint: Color) {
        self.hint
            .setTextColor(Some(&crate::mac::style::color(tint)));
    }

    /// Shows or hides the whole row. Lay the form out after.
    pub(super) fn set_hidden(&self, hidden: bool) {
        self.hidden.set(hidden);
        self.title.setHidden(hidden);
        self.hint
            .setHidden(hidden || self.hint.stringValue().length() == 0);
        for view in self.controls.borrow().iter() {
            view.setHidden(hidden);
        }
        if let Some(view) = self.below.borrow().as_ref() {
            view.setHidden(hidden);
        }
    }

    /// Places the row with its top at `y`. Returns its height.
    fn place(&self, y: f64) -> f64 {
        // Controls from the right edge in, each at the size it needs.
        let mut right = BODY_WIDTH - INSET;
        let mut tallest: f64 = 0.0;
        let controls = self.controls.borrow();
        let mut sizes = Vec::with_capacity(controls.len());
        for view in controls.iter().rev() {
            if view.isHidden() {
                sizes.push(None);
                continue;
            }
            let fit = view.fittingSize();
            let mut width = fit.width.ceil();
            if view.isKindOfClass(NSPopUpButton::class()) {
                width = width.max(MENU_MIN);
            }
            let h = fit.height.ceil();
            right -= width;
            sizes.push(Some((right, width, h)));
            right -= space::S8;
            tallest = tallest.max(h);
        }
        let text_w = (right + space::S8 - space::S16 - INSET).max(TEXT_MIN);
        let title_h = height(&self.title, text_w);
        let hint_shown = !self.hint.isHidden();
        let hint_h = if hint_shown {
            height(&self.hint, text_w)
        } else {
            0.0
        };
        let text_h = title_h + if hint_shown { 2.0 + hint_h } else { 0.0 };
        let head = (text_h.max(tallest) + 2.0 * PAD).max(MIN_ROW);
        let text_y = y + ((head - text_h) / 2.0).round();
        self.title.setFrame(NSRect::new(
            NSPoint::new(INSET, text_y),
            NSSize::new(text_w, title_h),
        ));
        if hint_shown {
            self.hint.setFrame(NSRect::new(
                NSPoint::new(INSET, text_y + title_h + 2.0),
                NSSize::new(text_w, hint_h),
            ));
        }
        for (view, size) in controls.iter().rev().zip(sizes) {
            if let Some((x, w, h)) = size {
                view.setFrame(NSRect::new(
                    NSPoint::new(x, y + ((head - h) / 2.0).round()),
                    NSSize::new(w, h),
                ));
            }
        }
        let below = self.below.borrow();
        match below.as_ref().filter(|v| !v.isHidden()) {
            Some(view) => {
                let h = view.frame().size.height;
                let top = y + head - space::S4;
                view.setFrame(NSRect::new(
                    NSPoint::new(INSET, top),
                    NSSize::new(INNER_WIDTH, h),
                ));
                top + h + PAD - y
            }
            None => head,
        }
    }
}

/// The height `field` needs wrapped at `width`.
fn height(field: &NSTextField, width: f64) -> f64 {
    field.setPreferredMaxLayoutWidth(width);
    field.intrinsicContentSize().height.ceil()
}

/// A switch that calls `toggle` with its new state.
pub(super) fn switch(cx: &Cx, toggle: impl Fn(bool) + 'static) -> Retained<NSSwitch> {
    let switch = NSSwitch::initWithFrame(NSSwitch::alloc(cx.mtm), NSRect::ZERO);
    switch.setControlSize(NSControlSize::Small);
    let weak = switch.clone();
    cx.on_action(&switch, move || {
        toggle(weak.state() == NSControlStateValueOn)
    });
    switch
}

/// Turns a switch on or off.
pub(super) fn set_on(switch: &NSSwitch, on: bool) {
    switch.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}

/// A pop-up menu of every option of `T`. `pick` runs with the chosen option.
pub(super) fn menu<T: Choice>(cx: &Cx, pick: impl Fn(T) + 'static) -> Retained<NSPopUpButton> {
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(cx.mtm), NSRect::ZERO, false);
    popup.setFont(Some(&font(cx.mtm, text::BODY, Face::Ui)));
    for option in T::ALL {
        popup.addItemWithTitle(&NSString::from_str(option.label()));
    }
    let weak = popup.clone();
    cx.on_action(&popup, move || {
        let index = usize::try_from(weak.indexOfSelectedItem()).unwrap_or(0);
        if let Some(option) = T::ALL.get(index) {
            pick(*option);
        }
    });
    popup
}

/// Selects `value` in a menu built by [`menu`].
pub(super) fn select<T: Choice>(popup: &NSPopUpButton, value: T) {
    popup.selectItemAtIndex(isize::try_from(index_of(value)).unwrap_or_default());
}

/// A quiet word on the right of a row, such as "Allowed".
pub(super) fn status(cx: &Cx, s: &str) -> Retained<NSTextField> {
    cx.label(s, text::SMALL, Color::Ink2)
}
