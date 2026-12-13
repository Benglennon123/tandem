//! The search section: which engine the command bar searches with, a custom
//! address for one, and live suggestions. Each engine in the menu shows its
//! site's icon once it has arrived.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSPopUpButton, NSSwitch, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_settings::{SearchEngine, SettingsError, validate_template};

use super::app_icon::site_image;
use super::form::{Form, INNER_WIDTH, set_on, switch};
use super::{Cx, Flipped, Section};
use crate::mac::IconWatcher;
use crate::mac::style::{color, font, set_text};
use crate::tokens::{Color, Face, settings, space, text};
/// Height of the custom URL field.
const FIELD_HEIGHT: f64 = 24.0;
/// Placeholder in the custom URL field.
const CUSTOM_PLACEHOLDER: &str = "https://example.com/search?q=%s";
/// Shown under the custom URL field when it is valid or empty.
const CUSTOM_HINT: &str = "Put %s where the search goes.";

pub(super) struct SearchSection {
    cx: Rc<Cx>,
    form: Form,
    menu: Retained<NSPopUpButton>,
    /// Holds the custom address field and its note, under the engine.
    custom_view: Retained<Flipped>,
    field: Retained<NSTextField>,
    note: Retained<NSTextField>,
    /// Live suggestions from the engine, on or off.
    suggest: Retained<NSSwitch>,
    /// True while the custom URL field shows.
    custom: Cell<bool>,
    /// Redraws the engines' icons as they arrive, while the section lives.
    watcher: RefCell<Option<IconWatcher>>,
}

/// The address whose site icon stands for `engine`.
fn icon_url(engine: &SearchEngine) -> String {
    engine.template().replace("%s", "")
}

impl SearchSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let mtm = cx.mtm;
        let menu =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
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
        let note = cx.label(CUSTOM_HINT, text::SMALL, Color::Ink2);
        let custom_view = Flipped::new(mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(INNER_WIDTH, FIELD_HEIGHT),
        ));
        note.setFrame(NSRect::new(
            NSPoint::new(0.0, FIELD_HEIGHT + space::S4),
            NSSize::new(INNER_WIDTH, text::SMALL.line),
        ));
        custom_view.addSubview(&field);
        custom_view.addSubview(&note);
        custom_view.set_height(FIELD_HEIGHT + space::S4 + text::SMALL.line);

        let prefs = Rc::clone(&cx.prefs);
        let suggest = switch(cx, move |on| prefs.update(|s| s.search.suggestions = on));

        let form = Form::new(mtm);
        let row = form.row(cx, "Search engine");
        row.control(&menu);
        row.below(&custom_view);
        form.row(cx, "Suggestions as you type").control(&suggest);

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            form,
            menu,
            custom_view,
            field,
            note,
            suggest,
            custom: Cell::new(false),
            watcher: RefCell::new(None),
        });
        let weak_icons = Rc::downgrade(&this);
        let watcher: IconWatcher = Rc::new(move || {
            if let Some(this) = weak_icons.upgrade() {
                this.show_icons();
            }
        });
        let urls: Vec<String> = SearchEngine::BUILT_IN.iter().map(icon_url).collect();
        cx.request_site_icons(&urls, &watcher);
        *this.watcher.borrow_mut() = Some(watcher);
        this.show_icons();

        let weak = Rc::downgrade(&this);
        cx.on_action(&this.menu, with(&weak, Self::menu_changed));
        cx.on_action(&this.field, with(&weak, Self::template_entered));
        this.refresh();
        this
    }

    /// Puts each engine's site icon beside its name, once it has arrived. Runs
    /// again when the appearance switches, so the icon suits it.
    fn show_icons(&self) {
        for (i, engine) in SearchEngine::BUILT_IN.iter().enumerate() {
            let Some(item) = self
                .menu
                .itemAtIndex(isize::try_from(i).unwrap_or_default())
            else {
                continue;
            };
            let image = self
                .cx
                .site_icon(&icon_url(engine))
                .and_then(|bytes| site_image(&bytes, settings::MENU_ICON));
            item.setImage(image.as_deref());
        }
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
                if let Some(window) = self.form.view().window() {
                    window.makeFirstResponder(Some(&self.field));
                }
            }
        }
        self.layout();
        self.cx.relayout();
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
        self.custom_view.setHidden(!self.custom.get());
        self.form.layout();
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
    fn view(&self) -> &NSView {
        self.form.view()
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
        set_on(&self.suggest, self.cx.prefs.get().search.suggestions);
        self.layout();
    }
}
