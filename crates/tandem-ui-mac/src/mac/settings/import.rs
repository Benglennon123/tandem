//! The import section: a one-time import of bookmarks and history from Safari and
//! Chrome.
//!
//! Each import first asks the human to pick the browser's folder, which is how
//! recent macOS lets one app read another's data. See `import_access`. The import
//! then runs on its own thread, so a large history never stalls the window. If
//! macOS still blocks it, the section offers Full Disk Access as a last resort.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView, NSWorkspace};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use tandem_import::{ImportError, Imported, Source};
use tandem_settings::{ImportRecord, Settings};

use super::import_access::{self, Access};
use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_right, place_text, plural};
use crate::mac::main_queue;
use crate::mac::style::{color, set_text};
use crate::tokens::{Color, space, text};

/// The Full Disk Access pane in System Settings.
const FULL_DISK_ACCESS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

/// The last resort, shown when macOS blocked an import even after a folder was picked.
const FULL_DISK_ACCESS_HELP: &str = "macOS still blocked access. \
    Open Full Disk Access in System Settings and turn on tandem. \
    Then quit and reopen tandem, and import again.";

/// Where one browser's import stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// Ready to import.
    Ready,
    /// The browser is not on this Mac.
    Missing,
    /// Running now.
    Running,
    /// Finished. Each browser imports once.
    Done(ImportRecord),
    /// macOS blocked access even after the folder was picked.
    Blocked,
    /// The human picked a folder that does not hold the browser's data.
    WrongFolder,
    /// The browser had nothing to import.
    Empty,
    /// Something went wrong.
    Failed,
}

impl State {
    fn initial(source: Source, settings: &Settings, present: bool) -> Self {
        let record = match source {
            Source::Safari => settings.import.safari,
            Source::Chrome => settings.import.chrome,
        };
        match record {
            Some(record) => Self::Done(record),
            None if present => Self::Ready,
            None => Self::Missing,
        }
    }

    fn line(&self, source: Source) -> (String, Color) {
        let s = match self {
            Self::Ready => match source {
                Source::Safari => "Bookmarks and history.".to_owned(),
                Source::Chrome => "Bookmarks and history from every profile.".to_owned(),
            },
            Self::WrongFolder => format!("That wasn't the {} folder.", source.name()),
            Self::Missing => "Not found on this Mac.".to_owned(),
            Self::Running => "Importing".to_owned(),
            Self::Done(r) => format!(
                "Imported {} and {}.",
                plural(r.bookmarks, "bookmark", "bookmarks"),
                plural(r.history, "page", "pages")
            ),
            Self::Blocked => "macOS blocked access.".to_owned(),
            Self::Empty => "Nothing to import.".to_owned(),
            Self::Failed => return ("Couldn't import. Try again.".to_owned(), Color::Danger),
        };
        (s, Color::Ink2)
    }

    fn can_start(&self) -> bool {
        matches!(
            self,
            Self::Ready | Self::Blocked | Self::WrongFolder | Self::Failed | Self::Empty
        )
    }

    fn button_title(&self) -> &'static str {
        match self {
            Self::Done(_) => "Imported",
            Self::Failed | Self::Blocked | Self::WrongFolder => "Try again",
            _ => "Import",
        }
    }
}

/// Merges stored imports into history, so the command bar finds them at once.
/// A failure is logged. The next launch tries again.
fn merge_into_history(profile: &std::path::Path) {
    let merged = tandem_history::HistoryStore::open(profile)
        .map_err(ImportError::from)
        .and_then(|store| tandem_import::merge_saved(profile, &store));
    if let Err(error) = merged {
        tracing::warn!(%error, "import not merged into history yet");
    }
}

struct Row {
    source: Source,
    name: Retained<NSTextField>,
    status: Retained<NSTextField>,
    button: Retained<NSButton>,
    state: RefCell<State>,
}

pub(super) struct ImportSection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    intro: Retained<NSTextField>,
    rows: Vec<Row>,
    help: Retained<NSTextField>,
    open_settings: Retained<NSButton>,
}

impl ImportSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let settings = cx.prefs.get();
            let rows = Source::ALL
                .into_iter()
                .map(|source| {
                    let weak = weak.clone();
                    let button = cx.button("Import", move || {
                        if let Some(this) = weak.upgrade() {
                            this.start(source);
                        }
                    });
                    let present = source.is_present(&cx.home);
                    Row {
                        source,
                        name: cx.label(source.name(), text::BODY, Color::Ink),
                        status: cx.label("", text::SMALL, Color::Ink2),
                        button,
                        state: RefCell::new(State::initial(source, &settings, present)),
                    }
                })
                .collect();
            let open_settings = cx.button("Open Full Disk Access", || {
                if let Some(url) = NSURL::URLWithString(&NSString::from_str(FULL_DISK_ACCESS_URL)) {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
            });
            Self {
                cx: Rc::clone(cx),
                view: Flipped::new(cx.mtm),
                intro: cx.paragraph(
                    "Bring your bookmarks and history over from another browser on this Mac. \
                     macOS asks you to choose the browser's folder, so tandem reads only what \
                     you allow. Cookies and passwords stay where they are.",
                    text::BODY,
                    Color::Ink2,
                ),
                rows,
                help: cx.paragraph(FULL_DISK_ACCESS_HELP, text::SMALL, Color::Ink2),
                open_settings,
            }
        });
        this.view.addSubview(&this.intro);
        for row in &this.rows {
            this.view.addSubview(&row.name);
            this.view.addSubview(&row.status);
            this.view.addSubview(&row.button);
        }
        this.view.addSubview(&this.help);
        this.view.addSubview(&this.open_settings);
        this.render();
        this
    }

    fn row(&self, source: Source) -> Option<&Row> {
        self.rows.iter().find(|r| r.source == source)
    }

    fn set_state(&self, source: Source, state: State) {
        if let Some(row) = self.row(source) {
            *row.state.borrow_mut() = state;
        }
        self.render();
        self.cx.relayout();
    }

    fn start(self: &Rc<Self>, source: Source) {
        if !self
            .row(source)
            .is_some_and(|r| r.state.borrow().can_start())
        {
            return;
        }
        match import_access::ask(self.cx.mtm, source, &self.cx.home) {
            Access::Granted => {}
            Access::Cancelled => return,
            Access::WrongFolder => {
                self.set_state(source, State::WrongFolder);
                return;
            }
        }
        self.set_state(source, State::Running);
        let home = self.cx.home.clone();
        let profile = self.cx.profile.clone();
        let weak = Rc::downgrade(self);
        main_queue::spawn(
            "tandem-import",
            move || {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let result = tandem_import::import(source, &home, &profile, now);
                if result.is_ok() {
                    merge_into_history(&profile);
                }
                (now, result)
            },
            move |(now, result)| {
                if let Some(this) = weak.upgrade() {
                    this.finished(source, now, result);
                }
            },
        );
    }

    fn finished(&self, source: Source, now: u64, result: Result<Imported, ImportError>) {
        let state = match result {
            Ok(data) => {
                let record = ImportRecord {
                    at_unix: now,
                    bookmarks: data.bookmarks.len(),
                    history: data.history.len(),
                };
                self.cx.prefs.update(|s| match source {
                    Source::Safari => s.import.safari = Some(record),
                    Source::Chrome => s.import.chrome = Some(record),
                });
                State::Done(record)
            }
            Err(ImportError::NeedsFullDiskAccess(_)) => State::Blocked,
            Err(ImportError::NotFound(_)) => State::Empty,
            Err(error) => {
                tracing::warn!(source = source.key(), %error, "import failed");
                State::Failed
            }
        };
        self.set_state(source, state);
    }

    fn render(&self) {
        let mut y = place_text(&self.intro, 0.0, 0.0, BODY_WIDTH) + space::S16;
        let mut blocked = false;
        for row in &self.rows {
            let state = row.state.borrow();
            let (line, tint) = state.line(row.source);
            set_text(&row.status, &line);
            row.status.setTextColor(Some(&color(tint)));
            row.button
                .setTitle(&NSString::from_str(state.button_title()));
            row.button.setEnabled(state.can_start());
            blocked |= *state == State::Blocked;

            let button_width = place_right(&row.button, y + space::S4, CONTROL_HEIGHT);
            let text_width = BODY_WIDTH - button_width - space::S16;
            row.name.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(text_width, text::BODY.line),
            ));
            row.status.setFrame(NSRect::new(
                NSPoint::new(0.0, y + text::BODY.line),
                NSSize::new(text_width, text::SMALL.line),
            ));
            y += text::BODY.line + text::SMALL.line + space::S12;
        }
        self.help.setHidden(!blocked);
        self.open_settings.setHidden(!blocked);
        if blocked {
            y += place_text(&self.help, 0.0, y, BODY_WIDTH) + space::S8;
            let width = self.open_settings.fittingSize().width.ceil();
            self.open_settings.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(width, CONTROL_HEIGHT),
            ));
            y += CONTROL_HEIGHT;
        } else {
            y -= space::S12;
        }
        self.view.set_height(y);
    }
}

impl Section for ImportSection {
    fn title(&self) -> &'static str {
        "Import"
    }

    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let settings = self.cx.prefs.get();
        for row in &self.rows {
            let mut state = row.state.borrow_mut();
            if *state == State::Running {
                continue;
            }
            // Another window, such as the welcome, may have imported since.
            let present = row.source.is_present(&self.cx.home);
            match State::initial(row.source, &settings, present) {
                done @ State::Done(_) => *state = done,
                State::Ready if *state == State::Missing => *state = State::Ready,
                _ => {}
            }
        }
        self.render();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_once() {
        let mut settings = Settings::default();
        assert_eq!(
            State::initial(Source::Chrome, &settings, true),
            State::Ready
        );
        assert_eq!(
            State::initial(Source::Chrome, &settings, false),
            State::Missing
        );
        let record = ImportRecord {
            at_unix: 1,
            bookmarks: 1,
            history: 3400,
        };
        settings.import.chrome = Some(record);
        let done = State::initial(Source::Chrome, &settings, true);
        assert!(!done.can_start());
        assert_eq!(
            done.line(Source::Chrome).0,
            "Imported 1 bookmark and 3,400 pages."
        );
    }

    #[test]
    fn blocked_safari_can_try_again() {
        assert!(State::Blocked.can_start());
        assert_eq!(State::Blocked.button_title(), "Try again");
        assert!(!State::Running.can_start());
        assert!(State::WrongFolder.can_start());
        assert_eq!(
            State::WrongFolder.line(Source::Chrome).0,
            "That wasn't the Chrome folder."
        );
    }
}
