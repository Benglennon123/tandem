//! The default browser section: shows which app opens links and lets tandem become it.
//!
//! macOS asks the human to confirm the change in a dialog of its own. The app bundle
//! registers the http and https schemes and the HTML document types in its
//! `Info.plist`, so it appears as a choice.

use std::rc::{Rc, Weak};
use std::sync::Mutex;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSView, NSWorkspace};
use objc2_foundation::{NSBundle, NSError, NSString, NSURL};

use super::form::{Form, Row};
use super::{Cx, Section};
use crate::mac::main_queue::{Ticket, ticket};

/// The schemes tandem asks to handle, in order. macOS confirms each change.
const SCHEMES: [&str; 2] = ["http", "https"];

pub(super) struct DefaultBrowserSection {
    form: Form,
    row: Rc<Row>,
    button: Retained<NSButton>,
}

/// Where the default browser stands.
#[derive(Debug, PartialEq, Eq)]
enum Status {
    /// tandem opens links.
    Tandem,
    /// Another app opens links. Holds its name, if known.
    Other(Option<String>),
    /// tandem is not running from an app bundle, so macOS cannot pick it.
    NoBundle,
}

impl Status {
    fn line(&self) -> String {
        match self {
            Self::Tandem => "tandem is your default browser.".to_owned(),
            Self::Other(Some(name)) => format!("{name} is your default browser."),
            Self::Other(None) => "tandem is not your default browser.".to_owned(),
            Self::NoBundle => {
                "Open tandem from its app bundle to make it your default browser.".to_owned()
            }
        }
    }

    /// The hint under the line.
    fn hint(&self) -> &'static str {
        match self {
            Self::Tandem => "Links you open in other apps open here.",
            Self::Other(_) => "Links you open in other apps open there. macOS asks you to confirm.",
            Self::NoBundle => "",
        }
    }
}

/// tandem's app bundle, when running from one.
fn own_bundle() -> Option<Retained<NSURL>> {
    let url = NSBundle::mainBundle().bundleURL();
    let path = url.path()?.to_string();
    path.ends_with(".app").then_some(url)
}

fn bundle_id(url: &NSURL) -> Option<String> {
    NSBundle::bundleWithURL(url)?
        .bundleIdentifier()
        .map(|id| id.to_string())
}

fn status() -> Status {
    let Some(own) = own_bundle() else {
        return Status::NoBundle;
    };
    let probe = NSURL::URLWithString(&NSString::from_str("https://example.com/"));
    let current = probe.and_then(|p| NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&p));
    let Some(current) = current else {
        return Status::Other(None);
    };
    if bundle_id(&current).is_some() && bundle_id(&current) == bundle_id(&own) {
        return Status::Tandem;
    }
    let name = current
        .lastPathComponent()
        .map(|n| n.to_string().trim_end_matches(".app").to_owned());
    Status::Other(name)
}

/// Whether tandem opens links, for the daily usage summary. None when tandem is
/// not running from an app bundle, so macOS cannot pick it.
#[must_use]
pub fn is_default_browser() -> Option<bool> {
    match status() {
        Status::Tandem => Some(true),
        Status::Other(_) => Some(false),
        Status::NoBundle => None,
    }
}

/// The bundle ID of the app that opens links now, if macOS names one.
pub(super) fn current_bundle_id() -> Option<String> {
    let probe = NSURL::URLWithString(&NSString::from_str("https://example.com/"))?;
    let current = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&probe)?;
    bundle_id(&current)
}

/// Asks macOS to make tandem the default browser, then runs `done` on the main
/// thread, whatever the human answered. Runs it at once outside an app bundle.
pub(super) fn make_default(done: Rc<dyn Fn()>) {
    match own_bundle() {
        Some(app) => set_default(app, &SCHEMES, done),
        None => done(),
    }
}

/// Asks macOS to make tandem the handler for `schemes`, one at a time, then runs `done`
/// on the main thread.
fn set_default(app: Retained<NSURL>, schemes: &'static [&'static str], done: Rc<dyn Fn()>) {
    let Some((scheme, rest)) = schemes.split_first() else {
        done();
        return;
    };
    let next_app = app.clone();
    let next: Ticket<bool> = ticket(move |ok| {
        if ok {
            set_default(next_app, rest, done);
        } else {
            done();
        }
    });
    let next = Mutex::new(Some(next));
    let handler = RcBlock::new(move |error: *mut NSError| {
        if !error.is_null() {
            // SAFETY: AppKit passes a valid error, or null, for the call.
            let error = unsafe { &*error };
            tracing::info!(code = error.code(), "default browser not changed");
        }
        if let Some(next) = next.lock().ok().and_then(|mut n| n.take()) {
            next.complete(error.is_null());
        }
    });
    NSWorkspace::sharedWorkspace()
        .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
            &app,
            &NSString::from_str(scheme),
            Some(&handler),
        );
}

impl DefaultBrowserSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let weak = weak.clone();
            let button = cx.button("Make default", move || {
                let Some(this) = weak.upgrade() else {
                    return;
                };
                this.button.setEnabled(false);
                let weak = Rc::downgrade(&this);
                make_default(Rc::new(move || {
                    if let Some(this) = weak.upgrade() {
                        this.refresh();
                    }
                }));
            });
            let form = Form::new(cx.mtm);
            let row = form.row(cx, "");
            row.control(&button);
            Self { form, row, button }
        });
        this.refresh();
        this
    }
}

impl Section for DefaultBrowserSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let status = status();
        self.row.set_title(&status.line());
        self.row.set_hint(status.hint());
        let other = matches!(status, Status::Other(_));
        self.button.setHidden(!other);
        self.button.setEnabled(other);
        self.form.layout();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines_are_calm() {
        assert_eq!(Status::Tandem.line(), "tandem is your default browser.");
        assert_eq!(
            Status::Other(Some("Safari".to_owned())).line(),
            "Safari is your default browser."
        );
        assert!(!Status::NoBundle.line().contains('!'));
    }
}
