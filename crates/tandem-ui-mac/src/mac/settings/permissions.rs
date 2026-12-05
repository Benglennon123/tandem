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
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use tandem_access::{Access, State};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_right, place_text};
use crate::mac::style::{set_text, text_width};
use crate::model::permissions::{ALLOW_ALL, RowEnd, summary};
use crate::tokens::{Color, space, text};

/// One permission's row.
struct Row {
    access: Access,
    name: Retained<NSTextField>,
    reason: Retained<NSTextField>,
    note: Retained<NSTextField>,
    button: Retained<NSButton>,
    /// Where it stands, once read.
    state: Cell<Option<State>>,
}

pub(super) struct PermissionsSection {
    cx: Weak<Cx>,
    view: Retained<Flipped>,
    all: Retained<NSButton>,
    line: Retained<NSTextField>,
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
            let rows = Access::ALL
                .into_iter()
                .map(|access| {
                    let weak = weak.clone();
                    Row {
                        access,
                        name: cx.label(access.name(), text::BODY, Color::Ink),
                        reason: cx.label(access.reason(), text::SMALL, Color::Ink2),
                        note: cx.label("", text::SMALL, Color::Ink2),
                        button: cx.button("", move || {
                            if let Some(this) = weak.upgrade() {
                                this.press(access);
                            }
                        }),
                        state: Cell::new(None),
                    }
                })
                .collect();
            Self {
                cx: Rc::downgrade(cx),
                view: Flipped::new(cx.mtm),
                all,
                line: cx.paragraph("", text::SMALL, Color::Ink2),
                rows,
                asking: Cell::new(false),
                reads: Cell::new(0),
                weak: RefCell::new(weak.clone()),
            }
        });
        this.view.addSubview(&this.all);
        this.view.addSubview(&this.line);
        for row in &this.rows {
            for view in [&*row.name as &NSView, &row.reason, &row.note, &row.button] {
                this.view.addSubview(view);
            }
        }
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
        set_text(&self.line, &summary(&states));

        let mut y = 0.0;
        let width = self.all.fittingSize().width.ceil();
        self.all.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(width, CONTROL_HEIGHT),
        ));
        let line_x = width + space::S12;
        let line_h = text::SMALL.line;
        self.line.setFrame(NSRect::new(
            NSPoint::new(line_x, y + ((CONTROL_HEIGHT - line_h) / 2.0).round()),
            NSSize::new(BODY_WIDTH - line_x, line_h),
        ));
        y += CONTROL_HEIGHT + space::S24;

        let block = text::BODY.line + text::SMALL.line;
        for row in &self.rows {
            let end = row.state.get().map(RowEnd::for_state);
            let mid = y + ((block - CONTROL_HEIGHT) / 2.0).round();
            let mut used = 0.0;
            match end.and_then(RowEnd::button) {
                Some(title) => {
                    row.button.setTitle(&NSString::from_str(title));
                    row.button.setHidden(false);
                    row.button.setEnabled(!self.asking.get());
                    used = place_right(&row.button, mid, CONTROL_HEIGHT);
                }
                None => row.button.setHidden(true),
            }
            let note = match end {
                Some(RowEnd::Note(words)) => words,
                _ => "",
            };
            set_text(&row.note, note);
            row.note.setHidden(note.is_empty());
            if !note.is_empty() {
                let w = text_width(&row.note);
                used = w;
                row.note.setFrame(NSRect::new(
                    NSPoint::new(
                        BODY_WIDTH - w,
                        y + ((block - text::SMALL.line) / 2.0).round(),
                    ),
                    NSSize::new(w, text::SMALL.line),
                ));
            }
            let left_w = BODY_WIDTH - used - space::S16;
            row.name.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(left_w, text::BODY.line),
            ));
            place_text(&row.reason, 0.0, y + text::BODY.line, left_w);
            y += block + space::S12;
        }
        self.view.set_height(y - space::S12);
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
        &self.view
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
