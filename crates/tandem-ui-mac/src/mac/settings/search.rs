//! The search section: which engine the command bar searches with.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSButton, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_settings::{SearchEngine, SettingsError, validate_template};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_text};
use crate::mac::style::{color, font, set_text};
use crate::tokens::{Color, Face, space, text};

/// Width of the engine menu.
const MENU_WIDTH: f64 = 200.0;
/// Height of the custom URL field.
const FIELD_HEIGHT: f64 = 24.0;
/// Placeholder in the custom URL field.
const CUSTOM_PLACEHOLDER: &str = "https://example.com/search?q=%s";
/// Shown under the custom URL field when it is valid or empty.
const CUSTOM_HINT: &str = "Put %s where the search goes.";

pub(super) struct SearchSection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    menu: Retained<NSPopUpButton>,
    hint: Retained<NSTextField>,
    field: Retained<NSTextField>,
    note: Retained<NSTextField>,
    /// Live suggestions from the engine, on or off.
    suggest: Retained<NSButton>,
    /// True while the custom URL field shows.
    custom: Cell<bool>,
}

impl SearchSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let mtm = cx.mtm;
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(MENU_WIDTH, CONTROL_HEIGHT),
        );
        let menu = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), frame, false);
        menu.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        for engine in SearchEngine::BUILT_IN {
            menu.addItemWithTitle(&NSString::from_str(engine.name()));
        }
        menu.addItemWithTitle(&NSString::from_str("Custom URL"));

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
        field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        field.setTextColor(Some(&color(Color::Ink)));
        field.setPlaceholderString(Some(&NSString::from_str(CUSTOM_PLACEHOLDER)));
        if let Some(cell) = field.cell() {
            cell.setSendsActionOnEndEditing(true);
        }

        // SAFETY: no target or action yet. `on_action` sets both.
        let suggest = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str("Show search suggestions as you type"),
                None,
                None,
                mtm,
            )
        };
        suggest.setFont(Some(&font(mtm, text::BODY, Face::Ui)));

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            view: Flipped::new(mtm),
            menu,
            hint: cx.paragraph(
                "Used when what you type in the command bar is not an address.",
                text::SMALL,
                Color::Ink2,
            ),
            field,
            note: cx.label(CUSTOM_HINT, text::SMALL, Color::Ink2),
            suggest,
            custom: Cell::new(false),
        });

        let name = cx.label("Search engine", text::BODY, Color::Ink);
        name.setFrame(NSRect::new(
            NSPoint::new(0.0, space::S4),
            NSSize::new(BODY_WIDTH - MENU_WIDTH - space::S16, text::BODY.line),
        ));
        this.menu.setFrame(NSRect::new(
            NSPoint::new(BODY_WIDTH - MENU_WIDTH, 0.0),
            NSSize::new(MENU_WIDTH, CONTROL_HEIGHT),
        ));
        for view in [
            &*name as &NSView,
            &*this.menu,
            &*this.hint,
            &*this.field,
            &*this.note,
            &*this.suggest,
        ] {
            this.view.addSubview(view);
        }

        let weak = Rc::downgrade(&this);
        cx.on_action(&this.menu, with(&weak, Self::menu_changed));
        cx.on_action(&this.field, with(&weak, Self::template_entered));
        cx.on_action(&this.suggest, with(&weak, Self::suggest_toggled));
        this.refresh();
        this
    }

    fn engine(&self) -> SearchEngine {
        self.cx.prefs.get().search.engine
    }

    fn menu_changed(&self) {
        let index = usize::try_from(self.menu.indexOfSelectedItem()).unwrap_or(0);
        match SearchEngine::BUILT_IN.get(index) {
            Some(engine) => {
                let engine = engine.clone();
                self.cx.prefs.update(|s| s.search.engine = engine);
                self.custom.set(false);
            }
            None => {
                self.custom.set(true);
                if let SearchEngine::Custom { template } = self.engine() {
                    self.field.setStringValue(&NSString::from_str(&template));
                }
                if let Some(window) = self.view.window() {
                    window.makeFirstResponder(Some(&self.field));
                }
            }
        }
        self.layout();
        self.cx.relayout();
    }

    fn suggest_toggled(&self) {
        let on = self.suggest.state() == NSControlStateValueOn;
        self.cx.prefs.update(|s| s.search.suggestions = on);
    }

    fn template_entered(&self) {
        let template = self.field.stringValue().to_string().trim().to_owned();
        if template.is_empty() {
            self.show_note(CUSTOM_HINT, Color::Ink2);
            return;
        }
        match validate_template(&template) {
            Ok(()) => {
                self.cx
                    .prefs
                    .update(|s| s.search.engine = SearchEngine::Custom { template });
                self.show_note(CUSTOM_HINT, Color::Ink2);
            }
            Err(SettingsError::MissingPlaceholder) => {
                self.show_note("Add %s where the search goes.", Color::Danger);
            }
            Err(_) => self.show_note("Use an address that starts with https://.", Color::Danger),
        }
    }

    fn show_note(&self, s: &str, tint: Color) {
        set_text(&self.note, s);
        self.note.setTextColor(Some(&color(tint)));
    }

    fn layout(&self) {
        let mut y = CONTROL_HEIGHT + space::S8;
        y += place_text(&self.hint, 0.0, y, BODY_WIDTH);
        let custom = self.custom.get();
        self.field.setHidden(!custom);
        self.note.setHidden(!custom);
        if custom {
            y += space::S12;
            self.field.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(BODY_WIDTH, FIELD_HEIGHT),
            ));
            y += FIELD_HEIGHT + space::S4;
            self.note.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(BODY_WIDTH, text::SMALL.line),
            ));
            y += text::SMALL.line;
        }
        y += space::S16;
        self.suggest.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(BODY_WIDTH, CONTROL_HEIGHT),
        ));
        y += CONTROL_HEIGHT;
        self.view.set_height(y);
    }
}

/// Wraps a method so a control can call it without keeping the section alive.
fn with(weak: &Weak<SearchSection>, f: fn(&SearchSection)) -> impl Fn() + 'static {
    let weak = weak.clone();
    move || {
        if let Some(this) = weak.upgrade() {
            f(&this);
        }
    }
}

impl Section for SearchSection {
    fn title(&self) -> &'static str {
        "Search"
    }

    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let engine = self.engine();
        let index = SearchEngine::BUILT_IN
            .iter()
            .position(|e| *e == engine)
            .unwrap_or(SearchEngine::BUILT_IN.len());
        self.menu
            .selectItemAtIndex(isize::try_from(index).unwrap_or_default());
        if let SearchEngine::Custom { template } = &engine {
            self.field.setStringValue(&NSString::from_str(template));
        }
        self.custom
            .set(matches!(engine, SearchEngine::Custom { .. }));
        let on = self.cx.prefs.get().search.suggestions;
        self.suggest.setState(if on {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        self.layout();
    }
}
