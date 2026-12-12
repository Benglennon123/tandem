//! The permissions section: what macOS lets tandem use for sites, with a button to
//! ask for each and one to ask for all of them in turn. The welcome and Settings
//! both show it.
//!
//! The states come from `tandem_access`, which talks to each framework. What a row
//! shows for a state is `model::permissions`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView, NSWorkspace};
use objc2_foundation::{NSString, NSURL};
use tandem_access::{Access, State};

use super::form::{self, Form};
use super::{Cx, Section};
use crate::mac::style::set_text;
use crate::model::permissions::{ALLOW_ALL, RowEnd, summary};

/// One permission's row.
struct Row {
    access: Access,
    note: Retained<NSTextField>,
    button: Retained<NSButton>,
    /// Where it stands, once read.
    state: Cell<Option<State>>,
}

pub(super) struct PermissionsSection {
    cx: Weak<Cx>,
    form: Form,
    all: Retained<NSButton>,
    /// The row that asks for all, its hint saying what is left.
    line: Rc<form::Row>,
    rows: Vec<Row>,
    /// True while Allow all walks the list.
    asking: Cell<bool>,
    /// Bumped on each refresh, so a slow answer from an older one is dropped.
    reads: Cell<u64>,
    /// Keeps the row buttons' callbacks reachable by index.
    weak: RefCell<Weak<Self>>,
}

impl PermissionsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let all = {
                let weak = weak.clone();
                cx.button(ALLOW_ALL, move || {
                    if let Some(this) = weak.upgrade() {
                        this.ask_all();
                    }
                })
            };
            let form = Form::new(cx.mtm);
            let line = form.row(cx, "All at once");
            line.control(&all);
            form.card();
            let rows = Access::ALL
                .into_iter()
                .map(|access| {
                    let weak = weak.clone();
                    // The form keeps the row.
                    let row = form.row(cx, access.name());
                    row.set_hint(access.reason());
                    let note = form::status(cx, "");
                    let button = cx.button("", move || {
                        if let Some(this) = weak.upgrade() {
                            this.press(access);
                        }
                    });
                    row.control(&note);
                    row.control(&button);
                    Row {
                        access,
                        note,
                        button,
                        state: Cell::new(None),
                    }
                })
                .collect();
            Self {
                cx: Rc::downgrade(cx),
                form,
                all,
                line,
                rows,
                asking: Cell::new(false),
                reads: Cell::new(0),
                weak: RefCell::new(weak.clone()),
            }
        });
        this.show();
        this
    }

    fn row(&self, access: Access) -> Option<&Row> {
        self.rows.iter().find(|r| r.access == access)
    }

    fn states(&self) -> Vec<(Access, State)> {
        self.rows
            .iter()
            .filter_map(|r| r.state.get().map(|s| (r.access, s)))
            .collect()
    }

    /// Records a row's state and shows it.
    fn set(&self, access: Access, state: State) {
        tracing::info!(?access, ?state, "permission state");
        if let Some(row) = self.row(access) {
            row.state.set(Some(state));
        }
        self.show();
    }

    /// A row's button: asks, or opens System Settings.
    fn press(&self, access: Access) {
        let state = self.row(access).and_then(|r| r.state.get());
        match state.map(RowEnd::for_state) {
            Some(RowEnd::Ask) => {
                let weak = self.weak.borrow().clone();
                tandem_access::ask(access, move |state| {
                    if let Some(this) = weak.upgrade() {
                        this.set(access, state);
                    }
                });
            }
            Some(RowEnd::OpenSettings) => open_system_settings(access),
            Some(RowEnd::Note(_)) | None => {}
        }
    }

    /// Asks for every row macOS has not asked about, one after another.
    fn ask_all(&self) {
        if self.asking.replace(true) {
            return;
        }
        let left = tandem_access::to_ask(&self.states());
        tracing::info!(count = left.len(), "asking for all permissions");
        ask_next(self.weak.borrow().clone(), left);
        self.show();
    }

    /// Shows every row's state and lays the section out.
    fn show(&self) {
        let states = self.states();
        let left = tandem_access::to_ask(&states);
        self.all.setEnabled(!self.asking.get() && !left.is_empty());
        self.line.set_hint(&summary(&states));
        for row in &self.rows {
            let end = row.state.get().map(RowEnd::for_state);
            match end.and_then(RowEnd::button) {
                Some(title) => {
                    row.button.setTitle(&NSString::from_str(title));
                    row.button.setHidden(false);
                    row.button.setEnabled(!self.asking.get());
                }
                None => row.button.setHidden(true),
            }
            let note = match end {
                Some(RowEnd::Note(words)) => words,
                _ => "",
            };
            set_text(&row.note, note);
            row.note.setHidden(note.is_empty());
        }
        self.form.layout();
        if let Some(cx) = self.cx.upgrade() {
            cx.relayout();
        }
    }
}

/// Asks for the first of `left`, then the rest once macOS answers.
fn ask_next(weak: Weak<PermissionsSection>, mut left: Vec<Access>) {
    if left.is_empty() {
        if let Some(this) = weak.upgrade() {
            this.asking.set(false);
            this.show();
        }
        return;
    }
    let access = left.remove(0);
    tandem_access::ask(access, move |state| {
        let Some(this) = weak.upgrade() else { return };
        this.set(access, state);
        ask_next(weak, left);
    });
}

impl Section for PermissionsSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let read = self.reads.get() + 1;
        self.reads.set(read);
        for row in &self.rows {
            let access = row.access;
            let weak = self.weak.borrow().clone();
            tandem_access::check(access, move |state| {
                if let Some(this) = weak.upgrade().filter(|t| t.reads.get() == read) {
                    this.set(access, state);
                }
            });
        }
    }
}

/// Opens the pane of System Settings where the human can turn `access` on.
pub fn open_system_settings(access: Access) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(access.settings_url())) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}
