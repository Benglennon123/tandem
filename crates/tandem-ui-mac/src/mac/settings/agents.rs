//! The agents section: the human's site rules for agents, and the form that adds
//! or edits one. See ADR 0050.
//!
//! Rules live in the profile's `site-rules.sqlite`, which the broker reads too. The
//! list is read again each time the pane shows, so a rule an agent just added is
//! there. Rows, wording and order are `model::site_rules`.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_core::RuleAuthor;
use tandem_site_rules::{SitePattern, SiteRuleStore};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_text};
use crate::mac::style::{color, font, label, set_text};
use crate::model::site_rules::{
    CANCEL, EDIT, EMPTY, Form, HINT, REMOVE, RULE_PLACEHOLDER, SITE_PLACEHOLDER, groups, problem,
};
use crate::tokens::{Color, Face, space, text};

/// Height of a text field.
const FIELD_HEIGHT: f64 = 24.0;
/// Width of the site field.
const SITE_WIDTH: f64 = 160.0;
/// Room on the right of a rule for its Edit and Remove buttons.
const ROW_BUTTONS: f64 = 152.0;

pub(super) struct AgentsSection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    /// `None` when the file could not be opened. The pane says so.
    store: Option<SiteRuleStore>,
    site: Retained<NSTextField>,
    rule: Retained<NSTextField>,
    submit: Retained<NSButton>,
    cancel: Retained<NSButton>,
    /// What went wrong with the form, in `danger`. Hidden when nothing did.
    note: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    /// The rules, built again on each refresh.
    list: Retained<Flipped>,
    form: Cell<Form>,
    me: Weak<Self>,
}

impl AgentsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let store = SiteRuleStore::open(&cx.profile)
            .inspect_err(|error| tracing::warn!(%error, "could not open site rules"))
            .ok();
        let this = Rc::new_cyclic(|me: &Weak<Self>| {
            let view = Flipped::new(cx.mtm);
            let site = field(cx, SITE_PLACEHOLDER);
            let rule = field(cx, RULE_PLACEHOLDER);
            let submit = cx.button(Form::Adding.button(), act(me, Self::submit));
            let cancel = cx.button(CANCEL, act(me, Self::cancel));
            cx.on_action(&site, act(me, Self::submit));
            cx.on_action(&rule, act(me, Self::submit));
            let note = cx.paragraph("", text::SMALL, Color::Danger);
            let hint = cx.paragraph(HINT, text::SMALL, Color::Ink2);
            let list = Flipped::new(cx.mtm);
            for v in [
                &*site as &NSView,
                &*rule,
                &*submit,
                &*cancel,
                &*note,
                &*hint,
                &*list,
            ] {
                view.addSubview(v);
            }
            Self {
                cx: Rc::clone(cx),
                view,
                store,
                site,
                rule,
                submit,
                cancel,
                note,
                hint,
                list,
                form: Cell::new(Form::Adding),
                me: me.clone(),
            }
        });
        if this.store.is_none() {
            this.show_note("Couldn't open your rules. Quit and reopen tandem to try again.");
        }
        this.refresh();
        this
    }

    /// Adds the rule in the form, or saves the one being edited.
    fn submit(&self) {
        let Some(store) = &self.store else { return };
        let site = self.site.stringValue().to_string();
        let text = self.rule.stringValue().to_string();
        let saved = SitePattern::parse(&site).and_then(|pattern| match self.form.get() {
            Form::Adding => store.add(&pattern, &text, RuleAuthor::Human).map(drop),
            Form::Editing(id) => store.edit(id, &pattern, &text).map(drop),
        });
        match saved {
            Ok(()) => {
                tracing::info!("site rule saved");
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
        let cx = &self.cx;
        let groups = groups(&self.rules());
        let mut y = 0.0;
        if groups.is_empty() {
            let empty = cx.paragraph(EMPTY, text::BODY, Color::Ink2);
            self.list.addSubview(&empty);
            y += place_text(&empty, 0.0, y, BODY_WIDTH);
        }
        for group in groups {
            let header = cx.label(&group.site, text::CAPTION, Color::Ink3);
            header.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(BODY_WIDTH, text::CAPTION.line),
            ));
            self.list.addSubview(&header);
            y += text::CAPTION.line + space::S4;
            for row in group.rules {
                let id = row.id;
                let rule = cx.paragraph(&row.text, text::BODY, Color::Ink);
                self.list.addSubview(&rule);
                let text_width = BODY_WIDTH - ROW_BUTTONS;
                let top = y;
                y += place_text(&rule, 0.0, y, text_width);
                // An agent's name is its voice: mono, in the accent.
                let meta = if row.by_agent {
                    label(cx.mtm, &row.meta, text::SMALL, Face::Mono, Color::Accent)
                } else {
                    cx.label(&row.meta, text::SMALL, Color::Ink2)
                };
                meta.setFrame(NSRect::new(
                    NSPoint::new(0.0, y),
                    NSSize::new(text_width, text::SMALL.line),
                ));
                self.list.addSubview(&meta);
                y += text::SMALL.line;
                let me = self.me.clone();
                let edit = cx.button(EDIT, move || {
                    if let Some(this) = me.upgrade() {
                        this.edit(id);
                    }
                });
                let me = self.me.clone();
                let remove = cx.button(REMOVE, move || {
                    if let Some(this) = me.upgrade() {
                        this.remove(id);
                    }
                });
                let mut x = BODY_WIDTH;
                for button in [&remove, &edit] {
                    let width = button.fittingSize().width.ceil();
                    x -= width;
                    button.setFrame(NSRect::new(
                        NSPoint::new(x, top),
                        NSSize::new(width, CONTROL_HEIGHT),
                    ));
                    x -= space::S4;
                    self.list.addSubview(button);
                }
                y = y.max(top + CONTROL_HEIGHT) + space::S12;
            }
            y += space::S8;
        }
        self.list.set_height(y);
    }

    /// Places the form, its notes and the list, and sets the section's height.
    fn layout(&self) {
        let form = self.form.get();
        let rule_x = SITE_WIDTH + space::S8;
        self.site.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(SITE_WIDTH, FIELD_HEIGHT),
        ));
        self.rule.setFrame(NSRect::new(
            NSPoint::new(rule_x, 0.0),
            NSSize::new(BODY_WIDTH - rule_x, FIELD_HEIGHT),
        ));
        let mut y = FIELD_HEIGHT + space::S8;
        self.submit.setTitle(&NSString::from_str(form.button()));
        let mut x = 0.0;
        for (button, shown) in [(&self.submit, true), (&self.cancel, form.can_cancel())] {
            button.setHidden(!shown);
            if shown {
                let width = button.fittingSize().width.ceil();
                button.setFrame(NSRect::new(
                    NSPoint::new(x, y),
                    NSSize::new(width, CONTROL_HEIGHT),
                ));
                x += width + space::S8;
            }
        }
        let enabled = self.store.is_some();
        self.submit.setEnabled(enabled);
        self.site.setEnabled(enabled);
        self.rule.setEnabled(enabled);
        y += CONTROL_HEIGHT + space::S8;
        if !self.note.isHidden() {
            y += place_text(&self.note, 0.0, y, BODY_WIDTH) + space::S4;
        }
        y += place_text(&self.hint, 0.0, y, BODY_WIDTH) + space::S24;
        let height = self.list.frame().size.height;
        self.list.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(BODY_WIDTH, height),
        ));
        self.view.set_height(y + height);
        self.cx.relayout();
    }
}

/// An editable one-line field with a placeholder.
fn field(cx: &Cx, placeholder: &str) -> Retained<NSTextField> {
    let field = NSTextField::initWithFrame(NSTextField::alloc(cx.mtm), NSRect::ZERO);
    field.setFont(Some(&font(cx.mtm, text::BODY, Face::Ui)));
    field.setTextColor(Some(&color(Color::Ink)));
    field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
    field
}

/// Wraps a method so a control can call it without keeping the section alive.
fn act(me: &Weak<AgentsSection>, f: fn(&AgentsSection)) -> impl Fn() + 'static {
    let me = me.clone();
    move || {
        if let Some(this) = me.upgrade() {
            f(&this);
        }
    }
}

impl Section for AgentsSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        self.rebuild();
        self.layout();
    }
}
