//! The welcome's Essentials step: the human's most visited sites, as checkboxes.
//!
//! Suggestions come from history on a background thread, through a connection of
//! the picker's own, so they include what the import just merged. Picking is
//! `model::welcome::suggest_essentials`.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::SystemTime;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSControlStateValueOff, NSControlStateValueOn, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, place_text};
use crate::mac::main_queue;
use crate::mac::style::font;
use crate::model::welcome::{
    EssentialSuggestion, MAX_SUGGESTIONS, NO_SUGGESTIONS, PRESELECTED, suggest_essentials,
};
use crate::tokens::{Color, Face, space, text};

/// Height of one suggestion row.
const ROW_HEIGHT: f64 = CONTROL_HEIGHT;

struct Row {
    suggestion: EssentialSuggestion,
    check: Retained<NSButton>,
    host: Retained<NSTextField>,
}

/// The picker's view and its rows.
pub(super) struct EssentialsPicker {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    empty: Retained<NSTextField>,
    rows: RefCell<Vec<Row>>,
}

impl EssentialsPicker {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            view: Flipped::new(cx.mtm),
            empty: cx.paragraph(NO_SUGGESTIONS, text::BODY, Color::Ink2),
            rows: RefCell::new(Vec::new()),
        });
        this.view.addSubview(&this.empty);
        this.render();
        this
    }

    pub(super) fn view(&self) -> &NSView {
        &self.view
    }

    /// Loads suggestions from history, leaving out the sites in `existing`.
    pub(super) fn load(self: &Rc<Self>, existing: Vec<String>) {
        let profile = self.cx.profile.clone();
        let weak: Weak<Self> = Rc::downgrade(self);
        main_queue::spawn(
            "tandem-welcome-essentials",
            move || {
                let entries = tandem_history::HistoryStore::open(&profile)
                    .and_then(|store| store.candidates("", SystemTime::now()));
                match entries {
                    Ok(entries) => suggest_essentials(&entries, &existing, MAX_SUGGESTIONS),
                    Err(error) => {
                        tracing::warn!(%error, "no essentials to suggest");
                        Vec::new()
                    }
                }
            },
            move |suggestions| {
                if let Some(this) = weak.upgrade() {
                    this.show(suggestions);
                }
            },
        );
    }

    /// The ticked suggestions, as URL and title, in order.
    pub(super) fn chosen(&self) -> Vec<(String, String)> {
        self.rows
            .borrow()
            .iter()
            .filter(|r| r.check.state() == NSControlStateValueOn)
            .map(|r| (r.suggestion.url.clone(), r.suggestion.title.clone()))
            .collect()
    }

    fn show(&self, suggestions: Vec<EssentialSuggestion>) {
        let same = {
            let rows = self.rows.borrow();
            rows.len() == suggestions.len()
                && rows
                    .iter()
                    .zip(&suggestions)
                    .all(|(r, s)| r.suggestion == *s)
        };
        if same {
            return;
        }
        for row in self.rows.borrow_mut().drain(..) {
            row.check.removeFromSuperview();
            row.host.removeFromSuperview();
        }
        let mtm = self.cx.mtm;
        let rows: Vec<Row> = suggestions
            .into_iter()
            .enumerate()
            .map(|(i, suggestion)| {
                // SAFETY: a checkbox needs no target. Its state is read on finish.
                let check = unsafe {
                    NSButton::checkboxWithTitle_target_action(
                        &NSString::from_str(&suggestion.title),
                        None,
                        None,
                        mtm,
                    )
                };
                check.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
                check.setState(if i < PRESELECTED {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
                let host = self.cx.label(&suggestion.host, text::SMALL, Color::Ink2);
                self.view.addSubview(&check);
                self.view.addSubview(&host);
                Row {
                    suggestion,
                    check,
                    host,
                }
            })
            .collect();
        *self.rows.borrow_mut() = rows;
        self.render();
        self.cx.relayout();
    }

    fn render(&self) {
        let rows = self.rows.borrow();
        self.empty.setHidden(!rows.is_empty());
        if rows.is_empty() {
            let height = place_text(&self.empty, 0.0, 0.0, BODY_WIDTH);
            self.view.set_height(height);
            return;
        }
        let half = BODY_WIDTH / 2.0;
        let mut y = 0.0;
        for row in rows.iter() {
            let width = row.check.fittingSize().width.ceil().min(half);
            row.check.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(width, ROW_HEIGHT),
            ));
            row.host.setFrame(NSRect::new(
                NSPoint::new(half + space::S8, y + (ROW_HEIGHT - text::SMALL.line) / 2.0),
                NSSize::new(half - space::S8, text::SMALL.line),
            ));
            y += ROW_HEIGHT;
        }
        self.view.set_height(y);
    }
}
