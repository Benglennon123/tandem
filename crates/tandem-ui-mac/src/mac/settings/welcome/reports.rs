//! The switches on the welcome's first step: blocking, and what tandem reports.
//!
//! Reporting is on by default, so the first thing the human sees says so and can
//! turn it off. One line of checkboxes, since the step is about something else.
//! Settings, Privacy has the same three with more words.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSControlStateValueOff, NSControlStateValueOn, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_settings::Settings;

use super::super::{BODY_WIDTH, Cx, Flipped, Section, place_text};
use crate::mac::style::font;
use crate::tokens::{Color, Face, space, text};

/// Under the checkboxes.
const NOTE: &str = "Reports never have your pages, your searches or what you type. Change these any time in Settings.";

/// One checkbox: its words and the setting it stands for.
struct Choice {
    words: &'static str,
    get: fn(&Settings) -> bool,
    set: fn(&mut Settings, bool),
}

const CHOICES: [Choice; 3] = [
    Choice {
        words: "Block ads and trackers",
        get: |s| s.blocking.ads_and_trackers,
        set: |s, on| s.blocking.ads_and_trackers = on,
    },
    Choice {
        words: "Share anonymous usage",
        get: |s| s.telemetry.usage,
        set: |s, on| s.telemetry.usage = on,
    },
    Choice {
        words: "Send crash reports",
        get: |s| s.telemetry.crash_reports,
        set: |s, on| s.telemetry.crash_reports = on,
    },
];

pub(super) struct Reports {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    boxes: Vec<Retained<NSButton>>,
    note: Retained<NSTextField>,
}

fn checkbox(mtm: MainThreadMarker, words: &str) -> Retained<NSButton> {
    // SAFETY: no target or action yet. `on_action` sets both.
    let checkbox = unsafe {
        NSButton::checkboxWithTitle_target_action(&NSString::from_str(words), None, None, mtm)
    };
    checkbox.setFont(Some(&font(mtm, text::SMALL, Face::Ui)));
    checkbox
}

impl Reports {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let view = Flipped::new(cx.mtm);
        let boxes = CHOICES
            .iter()
            .map(|choice| {
                let checkbox = checkbox(cx.mtm, choice.words);
                view.addSubview(&checkbox);
                let prefs = Rc::clone(&cx.prefs);
                let (source, set) = (checkbox.clone(), choice.set);
                cx.on_action(&checkbox, move || {
                    let on = source.state() == NSControlStateValueOn;
                    prefs.update(|s| set(s, on));
                });
                checkbox
            })
            .collect();
        let note = cx.paragraph(NOTE, text::SMALL, Color::Ink3);
        view.addSubview(&note);
        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            view,
            boxes,
            note,
        });
        this.refresh();
        this
    }
}

impl Section for Reports {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let settings = self.cx.prefs.get();
        let mut x = 0.0;
        for (checkbox, choice) in self.boxes.iter().zip(&CHOICES) {
            checkbox.setState(if (choice.get)(&settings) {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            let width = checkbox.fittingSize().width.ceil();
            checkbox.setFrame(NSRect::new(
                NSPoint::new(x, 0.0),
                NSSize::new(width, text::BODY.line),
            ));
            x += width + space::S16;
        }
        let top = text::BODY.line + space::S8;
        let height = place_text(&self.note, 0.0, top, BODY_WIDTH);
        self.view.set_height(top + height);
    }
}
