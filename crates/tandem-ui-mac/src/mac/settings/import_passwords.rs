//! Saved passwords from Chrome, Arc and Brave, below the import section's browsers.
//! See ADR 0070.
//!
//! An import first asks for the browser's folder, as the bookmarks import does. On
//! its own thread it then reads the browser's key from the Keychain, which shows the
//! macOS prompt for the Mac's password, decrypts the saved passwords and hands them
//! to the app's hook, which adds them to tandem's password store. No password is
//! kept here, logged or written anywhere else.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_import::{ImportError, Keychain, Source};

use super::import_access::{self, Access, Reads};
use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, place_right, place_text, plural};
use crate::mac::main_queue;
use crate::mac::style::{color, set_text};
use crate::tokens::{Color, space, text};

/// What the rows say above them.
const INTRO: &str = "Bring your saved passwords too. macOS asks for your Mac's password \
    so tandem can read them. Choose Allow. tandem fills them in for you on each site, \
    and never for an agent.";

/// Where one browser's password import stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// Ready to import.
    Ready,
    /// Running now.
    Running,
    /// Finished: how many came across, and how many could not be read.
    Done { added: usize, unreadable: usize },
    /// The browser has no saved passwords.
    Empty,
    /// The human did not allow the Keychain prompt.
    Denied,
    /// The human picked some other folder.
    WrongFolder,
    /// macOS blocked access even after the folder was picked.
    Blocked,
    /// Something went wrong.
    Failed,
}

impl State {
    fn line(&self, source: Source) -> (String, Color) {
        let s = match self {
            Self::Ready => format!("Your saved passwords in {}.", source.name()),
            Self::Running => "Importing".to_owned(),
            Self::Done { added, unreadable } => {
                let mut s = format!("Imported {}.", plural(*added, "password", "passwords"));
                if *unreadable > 0 {
                    s.push_str(&format!(" {unreadable} couldn't be read."));
                }
                s
            }
            Self::Empty => "No saved passwords.".to_owned(),
            Self::Denied => "Access wasn't allowed. Try again and choose Allow.".to_owned(),
            Self::WrongFolder => format!("That wasn't the {} folder.", source.name()),
            Self::Blocked => "macOS blocked access.".to_owned(),
            Self::Failed => return ("Couldn't import. Try again.".to_owned(), Color::Danger),
        };
        (s, Color::Ink2)
    }

    fn can_start(&self) -> bool {
        !matches!(self, Self::Running | Self::Done { .. })
    }

    fn button_title(&self) -> &'static str {
        match self {
            Self::Done { .. } => "Imported",
            Self::Ready | Self::Running | Self::Empty => "Import passwords",
            _ => "Try again",
        }
    }

    /// The state an import's outcome leaves.
    fn after(outcome: Result<(usize, usize), ImportError>, added: Option<usize>) -> Self {
        match (outcome, added) {
            (Ok((0, 0)), _) => Self::Empty,
            (Ok((_, unreadable)), Some(added)) => Self::Done { added, unreadable },
            (Ok(_), None) => Self::Failed,
            (Err(ImportError::KeychainDenied(_)), _) => Self::Denied,
            (Err(ImportError::NeedsFullDiskAccess(_)), _) => Self::Blocked,
            (Err(ImportError::KeychainMissing(_) | ImportError::NotFound(_)), _) => Self::Empty,
            (Err(_), _) => Self::Failed,
        }
    }
}

struct Row {
    source: Source,
    name: Retained<NSTextField>,
    status: Retained<NSTextField>,
    button: Retained<NSButton>,
    state: RefCell<State>,
}

/// The password rows: one per Chromium browser on this Mac.
pub(super) struct PasswordRows {
    cx: Rc<Cx>,
    intro: Retained<NSTextField>,
    rows: Vec<Row>,
}

impl PasswordRows {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        Rc::new_cyclic(|weak: &Weak<Self>| {
            let rows = Source::ALL
                .into_iter()
                .filter(|s| tandem_import::can_import_passwords(*s) && s.is_present(&cx.home))
                .map(|source| {
                    let weak = weak.clone();
                    Row {
                        source,
                        name: cx.label(
                            &format!("{} passwords", source.name()),
                            text::BODY,
                            Color::Ink,
                        ),
                        status: cx.paragraph("", text::SMALL, Color::Ink2),
                        button: cx.button("Import passwords", move || {
                            if let Some(this) = weak.upgrade() {
                                this.start(source);
                            }
                        }),
                        state: RefCell::new(State::Ready),
                    }
                })
                .collect();
            Self {
                cx: Rc::clone(cx),
                intro: cx.paragraph(INTRO, text::BODY, Color::Ink2),
                rows,
            }
        })
    }

    /// Adds the rows' views to the section's view.
    pub(super) fn add_to(&self, view: &NSView) {
        if self.rows.is_empty() {
            return;
        }
        view.addSubview(&self.intro);
        for row in &self.rows {
            view.addSubview(&row.name);
            view.addSubview(&row.status);
            view.addSubview(&row.button);
        }
    }

    /// Lays the rows out from `y`, a gap below the browsers, and returns the bottom.
    pub(super) fn render(&self, mut y: f64) -> f64 {
        if self.rows.is_empty() {
            return y - space::S12;
        }
        y += space::S8;
        y += place_text(&self.intro, 0.0, y, BODY_WIDTH) + space::S12;
        for row in &self.rows {
            let state = row.state.borrow();
            let (line, tint) = state.line(row.source);
            set_text(&row.status, &line);
            row.status.setTextColor(Some(&color(tint)));
            row.button
                .setTitle(&NSString::from_str(state.button_title()));
            row.button.setEnabled(state.can_start());
            let button_width = place_right(&row.button, y + space::S4, CONTROL_HEIGHT);
            let text_width = BODY_WIDTH - button_width - space::S16;
            row.name.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(text_width, text::BODY.line),
            ));
            let status =
                place_text(&row.status, 0.0, y + text::BODY.line, text_width).max(text::SMALL.line);
            y += text::BODY.line + status + space::S12;
        }
        y - space::S12
    }

    fn set_state(&self, source: Source, state: State) {
        if let Some(row) = self.rows.iter().find(|r| r.source == source) {
            *row.state.borrow_mut() = state;
        }
        self.cx.relayout();
    }

    fn start(self: &Rc<Self>, source: Source) {
        let ready = self
            .rows
            .iter()
            .find(|r| r.source == source)
            .is_some_and(|r| r.state.borrow().can_start());
        if !ready {
            return;
        }
        match import_access::ask(self.cx.mtm, source, &self.cx.home, Reads::Passwords) {
            Access::Granted => {}
            Access::Cancelled => return,
            Access::WrongFolder => {
                self.set_state(source, State::WrongFolder);
                return;
            }
        }
        let Some(hook) = self.cx.prefs.passwords_hook() else {
            tracing::warn!(browser = source.key(), "no password store to import into");
            self.set_state(source, State::Failed);
            return;
        };
        self.set_state(source, State::Running);
        let home = self.cx.home.clone();
        let weak = Rc::downgrade(self);
        main_queue::spawn(
            "tandem-import-passwords",
            move || {
                let read = tandem_import::read_passwords(source, &home, &Keychain);
                match read {
                    Ok(found) if found.passwords.is_empty() => (Ok((0, found.unreadable)), None),
                    Ok(found) => {
                        let read = found.passwords.len();
                        let unreadable = found.unreadable;
                        let added = hook(found.passwords);
                        (Ok((read, unreadable)), added)
                    }
                    Err(error) => (Err(error), None),
                }
            },
            move |(outcome, added): (Result<(usize, usize), ImportError>, Option<usize>)| {
                if let Err(error) = &outcome {
                    tracing::warn!(browser = source.key(), %error, "password import failed");
                }
                if let Some(this) = weak.upgrade() {
                    this.set_state(source, State::after(outcome, added));
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_say_what_happened() {
        assert_eq!(
            State::after(Ok((156, 2)), Some(154)),
            State::Done {
                added: 154,
                unreadable: 2
            }
        );
        assert_eq!(State::after(Ok((0, 0)), None), State::Empty);
        assert_eq!(State::after(Ok((5, 0)), None), State::Failed);
        assert_eq!(
            State::after(Err(ImportError::KeychainDenied(Source::Chrome)), None),
            State::Denied
        );
        assert_eq!(
            State::after(Err(ImportError::KeychainMissing(Source::Brave)), None),
            State::Empty
        );
    }

    #[test]
    fn lines_are_calm_and_name_the_count() {
        let done = State::Done {
            added: 1,
            unreadable: 0,
        };
        assert_eq!(done.line(Source::Chrome).0, "Imported 1 password.");
        let some = State::Done {
            added: 3400,
            unreadable: 2,
        };
        assert_eq!(
            some.line(Source::Chrome).0,
            "Imported 3,400 passwords. 2 couldn't be read."
        );
        assert!(!done.can_start());
        assert_eq!(State::Denied.button_title(), "Try again");
        assert_eq!(State::Failed.line(Source::Arc).1, Color::Danger);
        for state in [
            State::Ready,
            State::Denied,
            State::Empty,
            State::WrongFolder,
        ] {
            assert!(!state.line(Source::Brave).0.contains('!'));
        }
    }
}
