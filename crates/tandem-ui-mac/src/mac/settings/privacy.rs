//! The privacy section: ad and tracker blocking, the usage and crash
//! report switches, a way to see exactly what was sent, and Send feedback. The Privacy pane
//! stacks it with the site permissions. What tandem keeps of agents' work is in
//! the Agents pane.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSSwitch, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSString, NSURL};

use super::form::{Form, set_on, switch};
use super::{Cx, Section};
use crate::model::feedback;

/// Under the blocking switch.
const BLOCKING_HINT: &str = "Turn it off for one site from its tab menu.";
/// Under the usage switch.
const USAGE_HINT: &str = "Never the pages you visit, what you search or what you type.";
/// Under the crash report switch.
const CRASH_HINT: &str = "Addresses, paths and emails are taken out first.";
/// Under the reports in the welcome.
const WELCOME_HINT: &str = "Never your pages, your searches or what you type. \
     You can change this any time in Settings.";
/// Shown when this build cannot send anything.
const LOCAL_ONLY: &str = "This build sends nothing. Events only go to the log.";

pub(super) struct PrivacySection {
    cx: Rc<Cx>,
    form: Form,
    usage: Retained<NSSwitch>,
    crashes: Retained<NSSwitch>,
    blocking: Retained<NSSwitch>,
}

impl PrivacySection {
    /// The settings pane's version: blocking, then the reports and their log.
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        Self::build(cx, true)
    }

    /// The welcome's version: one card and one short line under it.
    pub(super) fn compact(cx: &Rc<Cx>) -> Rc<Self> {
        Self::build(cx, false)
    }

    fn build(cx: &Rc<Cx>, full: bool) -> Rc<Self> {
        let form = Form::new(cx.mtm);
        let prefs = Rc::clone(&cx.prefs);
        let blocking = switch(cx, move |on| {
            prefs.update(|s| s.blocking.ads_and_trackers = on);
        });
        let prefs = Rc::clone(&cx.prefs);
        let usage = switch(cx, move |on| prefs.update(|s| s.telemetry.usage = on));
        let prefs = Rc::clone(&cx.prefs);
        let crashes = switch(cx, move |on| {
            prefs.update(|s| s.telemetry.crash_reports = on);
        });

        let row = form.row(cx, "Block ads and trackers");
        if full {
            row.set_hint(BLOCKING_HINT);
            form.caption(cx, "Reports");
        }
        row.control(&blocking);
        let row = form.row(cx, "Share anonymous usage");
        if full {
            row.set_hint(USAGE_HINT);
        }
        row.control(&usage);
        let row = form.row(cx, "Send crash reports");
        if full {
            row.set_hint(CRASH_HINT);
        }
        row.control(&crashes);
        if full {
            let log = tandem_telemetry::log_path(&cx.profile);
            let row = form.row(cx, "What was sent");
            row.control(&cx.button("Show", move || reveal(&log)));
            if !tandem_telemetry::build_sends() {
                form.note(cx, LOCAL_ONLY);
            }
            form.caption(cx, "Feedback");
            let row = form.row(cx, feedback::TITLE);
            row.set_hint(feedback::SETTINGS_HINT);
            let mtm = cx.mtm;
            row.control(&cx.button(feedback::SETTINGS_BUTTON, move || {
                crate::mac::show_feedback(mtm);
            }));
        } else {
            form.note(cx, WELCOME_HINT);
        }

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            form,
            usage,
            crashes,
            blocking,
        });
        this.refresh();
        this
    }
}

/// Selects the log in Finder, or its folder when nothing was recorded yet.
fn reveal(log: &std::path::Path) {
    let target = if log.exists() {
        log
    } else {
        log.parent().unwrap_or(log)
    };
    let _ = std::fs::create_dir_all(target.parent().unwrap_or(target));
    let url = NSURL::fileURLWithPath(&NSString::from_str(&target.to_string_lossy()));
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

impl Section for PrivacySection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let s = self.cx.prefs.get();
        set_on(&self.usage, s.telemetry.usage);
        set_on(&self.crashes, s.telemetry.crash_reports);
        set_on(&self.blocking, s.blocking.ads_and_trackers);
        self.form.layout();
    }
}
