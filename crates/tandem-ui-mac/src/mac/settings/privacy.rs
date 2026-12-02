//! The privacy section: ad and tracker blocking (ADR 0048), the usage and crash
//! report switches, a way to see exactly what was sent, whether agent tabs keep a
//! replay (ADR 0034), and whether tandem keeps what agents did (ADR 0050).

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};

use super::rows::{ROW_STEP, checkbox, hint, set_checked};
use super::{CONTROL_HEIGHT, Cx, Flipped, Section};
use crate::tokens::space;

/// Under the blocking switch.
const BLOCKING_HINT: &str = "In your tabs and agents' tabs, with EasyList and EasyPrivacy. \
     If a site breaks, turn blocking off for it from its tab menu or the command bar.";
/// Under the usage switch.
const USAGE_HINT: &str = "Which features you use, such as split view or the command bar, and \
     which agent tools run. Never the pages you visit, what you search or what you type.";
/// Under the crash report switch.
const CRASH_HINT: &str = "Where tandem crashed or logged an error, named by its own code. \
     Addresses, paths and emails are taken out first.";
/// Under the replay switch.
const REPLAY_HINT: &str = "A picture of the page after each step an agent takes, so you can \
     watch what it did. Kept on this Mac until the tab closes. Never sent anywhere.";
/// Under the agent history switch.
const HISTORY_HINT: &str = "What each agent did, step by step, for the agents page. Typed \
     passwords and codes are never kept. Kept on this Mac for 30 days. Never sent anywhere. \
     Turning this off forgets it.";
/// Under both switches in the welcome, which has room for one short line.
const WELCOME_HINT: &str = "Never your pages, your searches or what you type. \
     You can change this any time in Settings.";
/// Shown when this build cannot send anything.
const LOCAL_ONLY: &str = "This build was made without a reporting key, so it sends nothing. \
     Events still go to the log, so you can see what would be sent.";

pub(super) struct PrivacySection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    usage: Retained<NSButton>,
    crashes: Retained<NSButton>,
    /// "Keep a replay of agent tabs". Not in the welcome.
    replay: Option<Retained<NSButton>>,
    /// "Keep agent history". Not in the welcome.
    history: Option<Retained<NSButton>>,
    /// "Block ads and trackers".
    blocking: Retained<NSButton>,
}

impl PrivacySection {
    /// The settings pane: both switches with their notes, and the log button.
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        Self::build(cx, true)
    }

    /// The welcome's version: blocking, both reporting switches and one short line.
    pub(super) fn compact(cx: &Rc<Cx>) -> Rc<Self> {
        Self::build(cx, false)
    }

    fn build(cx: &Rc<Cx>, full: bool) -> Rc<Self> {
        let view = Flipped::new(cx.mtm);
        let mut y = 0.0;
        let prefs = Rc::clone(&cx.prefs);
        let blocking = checkbox(cx, &view, "Block ads and trackers", y, move |on| {
            prefs.update(|s| s.blocking.ads_and_trackers = on);
        });
        y += ROW_STEP;
        y += if full {
            hint(cx, &view, BLOCKING_HINT, y) + space::S16
        } else {
            space::S8
        };
        let prefs = Rc::clone(&cx.prefs);
        let usage = checkbox(cx, &view, "Share anonymous usage", y, move |on| {
            prefs.update(|s| s.telemetry.usage = on);
        });
        y += ROW_STEP;
        if full {
            y += hint(cx, &view, USAGE_HINT, y) + space::S16;
        }
        let prefs = Rc::clone(&cx.prefs);
        let crashes = checkbox(cx, &view, "Send crash reports", y, move |on| {
            prefs.update(|s| s.telemetry.crash_reports = on);
        });
        y += ROW_STEP;
        if !full {
            y += hint(cx, &view, WELCOME_HINT, y);
            view.set_height(y);
            return Rc::new(Self {
                cx: Rc::clone(cx),
                view,
                usage,
                crashes,
                replay: None,
                history: None,
                blocking,
            })
            .refreshed();
        }
        y += hint(cx, &view, CRASH_HINT, y) + space::S16;
        let prefs = Rc::clone(&cx.prefs);
        let replay = checkbox(cx, &view, "Keep a replay of agent tabs", y, move |on| {
            prefs.update(|s| s.replay.frames = on);
        });
        y += ROW_STEP;
        y += hint(cx, &view, REPLAY_HINT, y) + space::S16;
        let prefs = Rc::clone(&cx.prefs);
        let history = checkbox(cx, &view, "Keep agent history", y, move |on| {
            prefs.update(|s| s.agents.keep_history = on);
        });
        y += ROW_STEP;
        y += hint(cx, &view, HISTORY_HINT, y) + space::S16;
        if !tandem_telemetry::build_sends() {
            y += hint(cx, &view, LOCAL_ONLY, y + space::S4) + space::S16;
        }
        let log = tandem_telemetry::log_path(&cx.profile);
        let show = cx.button("Show what was sent", move || reveal(&log));
        let width = show.fittingSize().width.ceil();
        show.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(width, CONTROL_HEIGHT),
        ));
        view.addSubview(&show);
        y += CONTROL_HEIGHT;
        view.set_height(y);

        Rc::new(Self {
            cx: Rc::clone(cx),
            view,
            usage,
            crashes,
            replay: Some(replay),
            history: Some(history),
            blocking,
        })
        .refreshed()
    }

    fn refreshed(self: Rc<Self>) -> Rc<Self> {
        self.refresh();
        self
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
        &self.view
    }

    fn refresh(&self) {
        let t = self.cx.prefs.get().telemetry;
        set_checked(&self.usage, t.usage);
        set_checked(&self.crashes, t.crash_reports);
        if let Some(replay) = &self.replay {
            set_checked(replay, self.cx.prefs.get().replay.frames);
        }
        if let Some(history) = &self.history {
            set_checked(history, self.cx.prefs.get().agents.keep_history);
        }
        set_checked(
            &self.blocking,
            self.cx.prefs.get().blocking.ads_and_trackers,
        );
    }
}
