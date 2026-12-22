//! The link rules, under the links menu in General: a form to add one, then every
//! rule with Edit and Remove. A rule sends links from other apps to one site to one
//! space.
//!
//! The form stays while the rules under it are built again after each change, so a
//! site half typed is never lost.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSControl, NSMenuItem, NSPopUpButton, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_core::SpaceKey;
use tandem_settings::LinkSite;

use super::form::{Form, INNER_WIDTH, Row};
use super::{CONTROL_HEIGHT, Cx, Flipped, Section};
use crate::mac::access;
use crate::mac::style::{color, font};
use crate::model::link_rules::{LinkSpace, opens_in};
use crate::tokens::{Color, Face, space, text};

/// Under the form's name.
const HINT: &str = "Its links from other apps open there as a tab, with that space's sign-ins.";
/// In place of the hint when the field holds no site.
const NOT_A_SITE: &str = "Type a site, such as github.com/work.";
/// In place of the hint when no space is picked.
const NO_SPACE: &str = "Choose a space.";
/// In the empty field.
const PLACEHOLDER: &str = "github.com/work";
/// Height of the site field.
const FIELD_HEIGHT: f64 = 24.0;
/// Width of the space menu beside it.
const MENU_WIDTH: f64 = 160.0;

/// The form and the rules.
pub(super) struct LinkRulesSection {
    cx: Rc<Cx>,
    form: Form,
    entry: Rc<Row>,
    /// Holds the field, the menu and the buttons, under the form's name.
    line: Retained<Flipped>,
    field: Retained<NSTextField>,
    menu: Retained<NSPopUpButton>,
    submit: Retained<NSButton>,
    cancel: Retained<NSButton>,
    /// The spaces the menu lists, in its order.
    spaces: RefCell<Vec<LinkSpace>>,
    /// The site whose rule the form changes. `None` while it adds one.
    editing: RefCell<Option<LinkSite>>,
    /// Holds `rules`.
    list: Retained<Flipped>,
    /// The rules shown now, built again after each change.
    rules: RefCell<Option<Form>>,
    weak: Weak<Self>,
}

impl LinkRulesSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let mtm = cx.mtm;
        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
        field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        field.setTextColor(Some(&color(Color::Ink)));
        field.setPlaceholderString(Some(&NSString::from_str(PLACEHOLDER)));
        access::name(&field, "Site");
        if let Some(cell) = field.cell() {
            // Return adds the rule. Leaving the field does not.
            cell.setSendsActionOnEndEditing(false);
        }
        let menu =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        menu.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        access::name(&menu, "Space");

        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let submit = cx.button("Add", call(weak, Self::submit));
            let cancel = cx.button("Cancel", call(weak, Self::stop_editing));
            let line = Flipped::new(mtm);
            line.addSubview(&field);
            line.addSubview(&menu);
            line.addSubview(&submit);
            line.addSubview(&cancel);
            line.set_height(CONTROL_HEIGHT);

            let form = Form::new(mtm);
            let entry = form.row(cx, "Open a site in a space");
            entry.set_hint(HINT);
            entry.below(&line);
            let list = Flipped::new(mtm);
            form.block(&list);
            Self {
                cx: Rc::clone(cx),
                form,
                entry,
                line,
                field,
                menu,
                submit,
                cancel,
                spaces: RefCell::new(Vec::new()),
                editing: RefCell::new(None),
                list,
                rules: RefCell::new(None),
                weak: weak.clone(),
            }
        });
        cx.on_action(&this.field, call(&this.weak, Self::submit));
        this.refresh();
        this
    }

    /// Adds the rule in the form, or saves the one it changes.
    fn submit(&self) {
        let Ok(site) = LinkSite::parse(&self.field.stringValue().to_string()) else {
            self.problem(NOT_A_SITE);
            return;
        };
        let Some(space) = self.picked() else {
            self.problem(NO_SPACE);
            return;
        };
        let old = self.editing.borrow().clone();
        self.cx.prefs.update(|s| match &old {
            Some(old) => s.links.rules.replace(old, site, space),
            None => s.links.rules.set(site, space),
        });
        self.stop_editing();
    }

    /// Empties the form, ready to add a rule.
    fn stop_editing(&self) {
        *self.editing.borrow_mut() = None;
        self.field.setStringValue(&NSString::from_str(""));
        self.changed();
    }

    /// Puts a rule in the form to change it.
    fn edit(&self, site: &LinkSite, space: SpaceKey) {
        *self.editing.borrow_mut() = Some(site.clone());
        self.field
            .setStringValue(&NSString::from_str(&site.to_string()));
        self.pick(Some(space));
        self.changed();
        if let Some(window) = self.form.view().window() {
            window.makeFirstResponder(Some(&self.field));
        }
    }

    fn remove(&self, site: &LinkSite) {
        self.cx.prefs.update(|s| s.links.rules.remove(site));
        if self.editing.borrow().as_ref() == Some(site) {
            self.stop_editing();
        } else {
            self.changed();
        }
    }

    /// Shows the rules as they are now and lays the page out.
    fn changed(&self) {
        self.build();
        self.cx.relayout();
    }

    fn problem(&self, s: &str) {
        self.entry.set_hint(s);
        self.entry.set_hint_tint(Color::Danger);
        self.form.layout();
        self.cx.relayout();
    }

    /// The space the menu shows.
    fn picked(&self) -> Option<SpaceKey> {
        let index = usize::try_from(self.menu.indexOfSelectedItem()).ok()?;
        self.spaces.borrow().get(index).map(|s| s.key)
    }

    /// Selects `space` in the menu, or nothing when it is gone.
    fn pick(&self, space: Option<SpaceKey>) {
        let index = self
            .spaces
            .borrow()
            .iter()
            .position(|s| Some(s.key) == space)
            .and_then(|i| isize::try_from(i).ok());
        self.menu.selectItemAtIndex(index.unwrap_or(-1));
    }

    /// Lists the open windows' spaces in the menu, keeping the one picked.
    fn list_spaces(&self) {
        let picked = self.picked();
        let first = self.spaces.borrow().is_empty();
        let spaces = self.cx.prefs.spaces();
        self.menu.removeAllItems();
        if let Some(menu) = self.menu.menu() {
            for space in &spaces {
                // Not `addItemWithTitle`, which drops an earlier item of that name.
                let item = NSMenuItem::new(self.cx.mtm);
                item.setTitle(&NSString::from_str(&space.name));
                menu.addItem(&item);
            }
        }
        let start = first.then(|| spaces.first().map(|s| s.key)).flatten();
        *self.spaces.borrow_mut() = spaces;
        self.pick(picked.or(start));
    }

    /// Builds the rules again and lays the section out.
    fn build(&self) {
        let editing = self.editing.borrow().is_some();
        self.submit
            .setTitle(&NSString::from_str(if editing { "Save" } else { "Add" }));
        self.cancel.setHidden(!editing);
        self.entry.set_hint(HINT);
        self.entry.set_hint_tint(Color::Ink2);
        self.place_line();

        if let Some(old) = self.rules.borrow_mut().take() {
            old.view().removeFromSuperview();
        }
        let rules = self.cx.prefs.get().links.rules;
        self.list.setHidden(rules.list().is_empty());
        if !rules.list().is_empty() {
            let form = Form::new(self.cx.mtm);
            for rule in rules.list() {
                let name = rule.site.to_string();
                let row = form.row(&self.cx, &name);
                row.set_hint(&opens_in(rule.space, &self.spaces.borrow()));
                let (site, space) = (rule.site.clone(), rule.space);
                row.control(&self.button("Edit", &name, move |s| s.edit(&site, space)));
                let site = rule.site.clone();
                row.control(&self.button("Remove", &name, move |s| s.remove(&site)));
            }
            form.layout();
            self.list.addSubview(form.view());
            self.list.set_height(form.view().frame().size.height);
            *self.rules.borrow_mut() = Some(form);
        }
        self.form.layout();
    }

    /// A button on the rule for `site`, which VoiceOver names with its site.
    fn button(
        &self,
        title: &str,
        site: &str,
        press: impl Fn(&Self) + 'static,
    ) -> Retained<NSButton> {
        let button = self.cx.button(title, call(&self.weak, press));
        access::name(&button, &format!("{title} {site}"));
        button
    }

    /// Places the form's controls: the buttons at the right, the menu before them and
    /// the field in what is left.
    fn place_line(&self) {
        let mut right = INNER_WIDTH;
        let mut put = |view: &NSControl, width: f64, height: f64| {
            right -= width;
            view.setFrame(NSRect::new(
                NSPoint::new(right, ((CONTROL_HEIGHT - height) / 2.0).round()),
                NSSize::new(width, height),
            ));
            right -= space::S8;
        };
        for button in [&self.cancel, &self.submit] {
            if !button.isHidden() {
                put(button, button.fittingSize().width.ceil(), CONTROL_HEIGHT);
            }
        }
        put(&self.menu, MENU_WIDTH, CONTROL_HEIGHT);
        self.field.setFrame(NSRect::new(
            NSPoint::new(0.0, ((CONTROL_HEIGHT - FIELD_HEIGHT) / 2.0).round()),
            NSSize::new(right, FIELD_HEIGHT),
        ));
        self.line.set_height(CONTROL_HEIGHT);
    }
}

/// Wraps `f` so a control can call it without keeping the section alive.
fn call(
    weak: &Weak<LinkRulesSection>,
    f: impl Fn(&LinkRulesSection) + 'static,
) -> impl Fn() + 'static {
    let weak = weak.clone();
    move || {
        if let Some(this) = weak.upgrade() {
            f(&this);
        }
    }
}

impl Section for LinkRulesSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        self.list_spaces();
        self.build();
    }
}
