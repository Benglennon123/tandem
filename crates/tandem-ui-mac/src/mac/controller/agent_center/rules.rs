//! Site rules on the agents page: the human's rules for agents, and the form that
//! adds or edits one. See ADR 0051.
//!
//! Rules live in the profile's `site-rules.sqlite`, which the broker reads too. The
//! list is read again each time the human picks Site rules, so a rule an agent just
//! added is there. Rows, wording and order are `model::site_rules`.
//!
//! The views are built once and kept, so the page's redraws while agents work never
//! clear what the human is typing.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSButton, NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSRect, NSSize, NSString};
use tandem_core::RuleAuthor;
use tandem_site_rules::{SitePattern, SiteRuleStore};

use super::body::rect;
use crate::mac::settings::{
    Bound, CONTROL_HEIGHT, Flipped, bind, paragraph, place_text, push_button,
};
use crate::mac::style::{color, font, label, set_text};
use crate::model::site_rules::{
    ABOUT, CANCEL, EDIT, EMPTY, Form, HINT, REMOVE, RULE_PLACEHOLDER, SITE_PLACEHOLDER, TITLE,
    groups, problem,
};
use crate::tokens::{Color, Face, space, text};

/// Height of a text field.
const FIELD_HEIGHT: f64 = 24.0;
/// Width of the site field.
const SITE_WIDTH: f64 = 160.0;
/// Room on the right of a rule for its Edit and Remove buttons.
const ROW_BUTTONS: f64 = 152.0;

/// The rules and their form, in a column that scrolls.
pub(super) struct Rules {
    mtm: MainThreadMarker,
    scroll: Retained<NSScrollView>,
    view: Retained<Flipped>,
    /// `None` when the file could not be opened. The pane says so.
    store: Option<SiteRuleStore>,
    site: Retained<NSTextField>,
    rule: Retained<NSTextField>,
    submit: Retained<NSButton>,
    cancel: Retained<NSButton>,
    /// What went wrong with the form, in `danger`. Hidden when nothing did.
    note: Retained<NSTextField>,
    title: Retained<NSTextField>,
    about: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    /// The rules, built again on each refresh.
    list: Retained<Flipped>,
    form: Cell<Form>,
    /// The column's width, set by the page.
    width: Cell<f64>,
    /// Targets of the form's controls, kept as long as they are.
    _bound: Vec<Bound>,
    /// Targets of the list's buttons, this build's and the one before. A press on
    /// Remove rebuilds the list from inside its own target, so that target lives
    /// one more build.
    row_bound: RefCell<[Vec<Bound>; 2]>,
    me: Weak<Self>,
}

impl Rules {
    /// Builds the column, hidden, on `parent`. Rules are read from `profile`.
    pub(super) fn new(mtm: MainThreadMarker, profile: &Path, parent: &NSView) -> Rc<Self> {
        let store = SiteRuleStore::open(profile)
            .inspect_err(|error| tracing::warn!(%error, "could not open site rules"))
            .ok();
        let this = Rc::new_cyclic(|me: &Weak<Self>| {
            let mut bound = Vec::new();
            let view = Flipped::new(mtm);
            let title = label(mtm, TITLE, text::NAME, Face::Display, Color::Ink);
            let about = paragraph(mtm, ABOUT, text::BODY, Color::Ink2);
            let site = field(mtm, SITE_PLACEHOLDER);
            let rule = field(mtm, RULE_PLACEHOLDER);
            let (submit, b) = push_button(mtm, Form::Adding.button(), act(me, Self::submit));
            bound.push(b);
            let (cancel, b) = push_button(mtm, CANCEL, act(me, Self::cancel));
            bound.push(b);
            bound.push(bind(mtm, &site, act(me, Self::submit)));
            bound.push(bind(mtm, &rule, act(me, Self::submit)));
            let note = paragraph(mtm, "", text::SMALL, Color::Danger);
            note.setHidden(true);
            let hint = paragraph(mtm, HINT, text::SMALL, Color::Ink2);
            let list = Flipped::new(mtm);
            for v in [
                &*title as &NSView,
                &*about,
                &*site,
                &*rule,
                &*submit,
                &*cancel,
                &*note,
                &*hint,
                &*list,
            ] {
                view.addSubview(v);
            }
            let scroll = super::page::scroll_view(mtm);
            scroll.setDocumentView(Some(&view));
            scroll.setHidden(true);
            parent.addSubview(&scroll);
            Self {
                mtm,
                scroll,
                view,
                store,
                site,
                rule,
                submit,
                cancel,
                note,
                title,
                about,
                hint,
                list,
                form: Cell::new(Form::Adding),
                width: Cell::new(0.0),
                _bound: bound,
                row_bound: RefCell::new([Vec::new(), Vec::new()]),
                me: me.clone(),
            }
        });
        if this.store.is_none() {
            this.show_note("Couldn't open your rules. Quit and reopen tandem to try again.");
        }
        this
    }

    /// The scroll view, so the page can pass it wheel scrolls.
    pub(super) fn scroll(&self) -> &NSScrollView {
        &self.scroll
    }

    /// Reads the rules again and lays the column out.
    pub(super) fn refresh(&self) {
        self.rebuild();
        self.layout();
    }

    /// Shows the column at `frame`, `width` wide inside it, or hides it.
    pub(super) fn place(&self, frame: Option<NSRect>, width: f64) {
        self.scroll.setHidden(frame.is_none());
        let Some(frame) = frame else { return };
        self.scroll.setFrame(frame);
        if (self.width.replace(width) - width).abs() > f64::EPSILON {
            self.rebuild();
            self.layout();
        }
    }

    /// Adds the rule in the form, or saves the one being edited.
    fn submit(&self) {
        let Some(store) = &self.store else { return };
        let site = self.site.stringValue().to_string();
        let text = self.rule.stringValue().to_string();
        let adding = matches!(self.form.get(), Form::Adding);
        let saved = SitePattern::parse(&site).and_then(|pattern| match self.form.get() {
            Form::Adding => store.add(&pattern, &text, RuleAuthor::Human).map(drop),
            Form::Editing(id) => store.edit(id, &pattern, &text).map(drop),
        });
        match saved {
            Ok(()) => {
                tracing::info!("site rule saved");
                if adding {
                    crate::mac::usage::feature_via(
                        tandem_telemetry::Feature::SiteRuleAdded,
                        tandem_telemetry::Via::Mouse,
                    );
                }
                self.reset_form();
                self.refresh();
            }
            Err(error) => {
                self.show_note(&problem(&error));
                self.layout();
            }
        }
    }

    /// Leaves editing without saving.
    fn cancel(&self) {
        self.reset_form();
        self.layout();
    }

    /// Loads a rule into the form to edit it.
    fn edit(&self, id: i64) {
        let Some(rule) = self.rules().into_iter().find(|r| r.id == id) else {
            return;
        };
        self.site.setStringValue(&NSString::from_str(&rule.site));
        self.rule.setStringValue(&NSString::from_str(&rule.text));
        self.form.set(Form::Editing(id));
        self.note.setHidden(true);
        if let Some(window) = self.view.window() {
            window.makeFirstResponder(Some(&self.rule));
        }
        self.layout();
    }

    fn remove(&self, id: i64) {
        let Some(store) = &self.store else { return };
        if let Err(error) = store.remove(id) {
            tracing::warn!(%error, "could not remove a site rule");
            self.show_note(&problem(&error));
        }
        if self.form.get() == Form::Editing(id) {
            self.reset_form();
        }
        self.refresh();
    }

    fn reset_form(&self) {
        self.form.set(Form::Adding);
        self.site.setStringValue(&NSString::from_str(""));
        self.rule.setStringValue(&NSString::from_str(""));
        self.note.setHidden(true);
    }

    fn show_note(&self, s: &str) {
        set_text(&self.note, s);
        self.note.setHidden(false);
    }

    fn rules(&self) -> Vec<tandem_core::SiteRule> {
        let Some(store) = &self.store else {
            return Vec::new();
        };
        store.list().unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read site rules");
            Vec::new()
        })
    }

    /// Builds the list of rules again from the file.
    fn rebuild(&self) {
        for v in self.list.subviews().iter() {
            v.removeFromSuperview();
        }
        let mtm = self.mtm;
        let width = self.width.get();
        let mut bound = Vec::new();
        let groups = groups(&self.rules());
        let mut y = 0.0;
        if groups.is_empty() {
            let empty = paragraph(mtm, EMPTY, text::BODY, Color::Ink2);
            self.list.addSubview(&empty);
            y += place_text(&empty, 0.0, y, width);
        }
        for group in groups {
            let header = label(mtm, &group.site, text::CAPTION, Face::Ui, Color::Ink3);
            header.setFrame(rect(0.0, y, width, text::CAPTION.line));
            self.list.addSubview(&header);
            y += text::CAPTION.line + space::S4;
            for row in group.rules {
                let id = row.id;
                let rule = paragraph(mtm, &row.text, text::BODY, Color::Ink);
                self.list.addSubview(&rule);
                let text_width = (width - ROW_BUTTONS).max(0.0);
                let top = y;
                y += place_text(&rule, 0.0, y, text_width);
                // An agent's name is its voice: mono, in the accent.
                let meta = if row.by_agent {
                    label(mtm, &row.meta, text::SMALL, Face::Mono, Color::Accent)
                } else {
                    label(mtm, &row.meta, text::SMALL, Face::Ui, Color::Ink2)
                };
                meta.setFrame(rect(0.0, y, text_width, text::SMALL.line));
                self.list.addSubview(&meta);
                y += text::SMALL.line;
                let (edit, b) = push_button(mtm, EDIT, on_row(&self.me, id, Self::edit));
                bound.push(b);
                let (remove, b) = push_button(mtm, REMOVE, on_row(&self.me, id, Self::remove));
                bound.push(b);
                let mut x = width;
                for button in [&remove, &edit] {
                    let w = button.fittingSize().width.ceil();
                    x -= w;
                    button.setFrame(rect(x, top, w, CONTROL_HEIGHT));
                    x -= space::S4;
                    self.list.addSubview(button);
                }
                y = y.max(top + CONTROL_HEIGHT) + space::S12;
            }
            y += space::S8;
        }
        self.list.setFrameSize(NSSize::new(width, y));
        let mut kept = self.row_bound.borrow_mut();
        let last = std::mem::replace(&mut kept[0], bound);
        let older = std::mem::replace(&mut kept[1], last);
        drop(kept);
        drop(older);
    }

    /// Places the heading, the form, its notes and the list.
    fn layout(&self) {
        let width = self.width.get();
        self.title.setFrame(rect(0.0, 0.0, width, text::NAME.line));
        let mut y = text::NAME.line + space::S8;
        y += place_text(&self.about, 0.0, y, width) + space::S24;
        let form = self.form.get();
        let rule_x = SITE_WIDTH + space::S8;
        self.site.setFrame(rect(0.0, y, SITE_WIDTH, FIELD_HEIGHT));
        self.rule
            .setFrame(rect(rule_x, y, (width - rule_x).max(0.0), FIELD_HEIGHT));
        y += FIELD_HEIGHT + space::S8;
        self.submit.setTitle(&NSString::from_str(form.button()));
        let mut x = 0.0;
        for (button, shown) in [(&self.submit, true), (&self.cancel, form.can_cancel())] {
            button.setHidden(!shown);
            if shown {
                let w = button.fittingSize().width.ceil();
                button.setFrame(rect(x, y, w, CONTROL_HEIGHT));
                x += w + space::S8;
            }
        }
        let enabled = self.store.is_some();
        self.submit.setEnabled(enabled);
        self.site.setEnabled(enabled);
        self.rule.setEnabled(enabled);
        y += CONTROL_HEIGHT + space::S8;
        if !self.note.isHidden() {
            y += place_text(&self.note, 0.0, y, width) + space::S4;
        }
        y += place_text(&self.hint, 0.0, y, width) + space::S24;
        let height = self.list.frame().size.height;
        self.list.setFrame(rect(0.0, y, width, height));
        self.view
            .setFrameSize(NSSize::new(width, y + height + space::S48));
    }
}

/// An editable one-line field with a placeholder.
fn field(mtm: MainThreadMarker, placeholder: &str) -> Retained<NSTextField> {
    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
    field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
    field.setTextColor(Some(&color(Color::Ink)));
    field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
    field
}

/// Wraps a method so a control can call it without keeping the rules alive.
fn act(me: &Weak<Rules>, f: fn(&Rules)) -> impl Fn() + 'static {
    let me = me.clone();
    move || {
        if let Some(this) = me.upgrade() {
            f(&this);
        }
    }
}

/// Wraps a method on one rule, by its id.
fn on_row(me: &Weak<Rules>, id: i64, f: fn(&Rules, i64)) -> impl Fn() + 'static {
    let me = me.clone();
    move || {
        if let Some(this) = me.upgrade() {
            f(&this, id);
        }
    }
}
