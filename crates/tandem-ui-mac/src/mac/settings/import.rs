//! The import section: a one-time import of bookmarks and history from Safari,
//! Chrome, Arc, Brave, Zen and Firefox.
//!
//! Each import first asks the human to pick the browser's folder, which is how
//! recent macOS lets one app read another's data. See `import_access`. The import
//! then runs on its own thread, so a large history never stalls the window. If
//! macOS still blocks it, the section offers Full Disk Access as a last resort.
//!
//! When the human leaves the checkbox on, an import's bookmark folders also become
//! Pinned folders, in the window they use. The plan is `model::import_setup`.
//!
//! Each browser on this Mac is one row with one button, led by the browser's own
//! app icon. In a build that keeps
//! passwords a second checkbox brings those too, after the bookmarks and history.
//! See `import_passwords`.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSButton, NSControlStateValueOff, NSControlStateValueOn, NSImageScaling, NSImageView,
    NSTextField, NSView, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use tandem_import::{ImportError, Imported, Source};
use tandem_settings::{ImportRecord, Settings};

use super::app_icon::app_icon;
use super::import_access::{self, Access, Reads};
use super::import_passwords::{self, Passwords};
use super::import_sources::{added_line, ready_line, record, set_record};
use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_right, place_text, plural};
use crate::mac::main_queue;
use crate::mac::style::{self, color, font, set_text};
use crate::mac::views::{Fill, Surface};
use crate::model::browser::ImportedCounts;
use crate::model::import_setup::ImportSetup;
use crate::tokens::{Color, Face, HAIRLINE, radius, settings, space, text};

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
        match record(&settings.import, source) {
            Some(record) => Self::Done(record),
            None if present => Self::Ready,
            None => Self::Missing,
        }
    }

    fn line(&self, source: Source, passwords: bool) -> (String, Color) {
        let s = match self {
            Self::Ready => ready_line(source, passwords).to_owned(),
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

/// What the row's button says and whether it works. `passwords` is where the
/// browser's passwords stand, or `None` when an import leaves them alone.
fn button(state: &State, passwords: Option<&Passwords>) -> (&'static str, bool) {
    if passwords == Some(&Passwords::Running) {
        return (state.button_title(), false);
    }
    match (state, passwords) {
        (State::Done(_) | State::Empty, Some(p)) if p.can_start() => (p.button_title(), true),
        _ => (state.button_title(), state.can_start()),
    }
}

/// One of the checkboxes above the browsers.
fn checkbox(cx: &Cx, title: &str) -> Retained<NSButton> {
    // SAFETY: no target or action yet. `on_action` sets both.
    let checkbox = unsafe {
        NSButton::checkboxWithTitle_target_action(&NSString::from_str(title), None, None, cx.mtm)
    };
    checkbox.setFont(Some(&font(cx.mtm, text::BODY, Face::Ui)));
    checkbox
}

/// Every browser, the one with bundle ID `default` first.
fn default_first(default: Option<&str>) -> Vec<Source> {
    let mut sources = Source::ALL.to_vec();
    sources.sort_by_key(|s| default != Some(s.bundle_id()));
    sources
}

/// How many passwords an earlier import from `source` brought, if it did.
fn kept(settings: &Settings, source: Source) -> Option<usize> {
    record(&settings.import, source).and_then(|r| r.passwords)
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
    /// The browser's app icon. Hidden when the app is gone.
    icon: Retained<NSImageView>,
    name: Retained<NSTextField>,
    /// Says this is the default browser, in the welcome.
    tag: Option<Retained<NSTextField>>,
    /// Parts it from the row above, in the welcome's card.
    line: Retained<Surface>,
    status: Retained<NSTextField>,
    button: Retained<NSButton>,
    state: RefCell<State>,
    passwords: RefCell<Passwords>,
    /// What this import added to the sidebar, until the window closes.
    added: RefCell<ImportedCounts>,
}

pub(super) struct ImportSection {
    cx: Rc<Cx>,
    /// The welcome's version: the browsers, the default one first, and only the
    /// passwords checkbox.
    brief: bool,
    view: Retained<Flipped>,
    /// Behind the browsers in the welcome.
    card: Retained<Surface>,
    intro: Retained<NSTextField>,
    rows: Vec<Row>,
    /// Turns imported folders into Pinned folders.
    sidebar: Retained<NSButton>,
    /// Brings saved passwords too. Hidden in a build that keeps none.
    with_passwords: Retained<NSButton>,
    /// Shown when there is no browser to import from.
    none: Retained<NSTextField>,
    help: Retained<NSTextField>,
    open_settings: Retained<NSButton>,
}

impl ImportSection {
    /// The settings pane's version.
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        Self::build(cx, false)
    }

    /// The welcome's version, in fewer words.
    pub(super) fn brief(cx: &Rc<Cx>) -> Rc<Self> {
        Self::build(cx, true)
    }

    /// True while an import reads bookmarks and history.
    pub(super) fn running(&self) -> bool {
        self.any(|s| *s == State::Running)
    }

    /// True once a browser was imported.
    pub(super) fn imported_any(&self) -> bool {
        self.any(|s| matches!(s, State::Done(_)))
    }

    /// True once a browser was imported, or when there is none to import from.
    pub(super) fn nothing_left(&self) -> bool {
        self.imported_any() || !self.any(|s| *s != State::Missing)
    }

    fn any(&self, is: impl Fn(&State) -> bool) -> bool {
        self.rows.iter().any(|r| is(&r.state.borrow()))
    }

    fn build(cx: &Rc<Cx>, brief: bool) -> Rc<Self> {
        let default = if brief {
            super::default_browser::current_bundle_id()
        } else {
            None
        };
        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let settings = cx.prefs.get();
            let rows = default_first(default.as_deref())
                .into_iter()
                .map(|source| {
                    let weak = weak.clone();
                    let button = cx.button("Import", move || {
                        if let Some(this) = weak.upgrade() {
                            this.start(source);
                        }
                    });
                    let present = source.is_present(&cx.home);
                    let icon = NSImageView::initWithFrame(
                        NSImageView::alloc(cx.mtm),
                        NSRect::new(
                            NSPoint::new(0.0, 0.0),
                            NSSize::new(settings::IMPORT_ICON, settings::IMPORT_ICON),
                        ),
                    );
                    icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
                    let image = app_icon(source.bundle_id(), settings::IMPORT_ICON);
                    icon.setImage(image.as_deref());
                    Row {
                        source,
                        icon,
                        name: cx.label(source.name(), text::BODY, Color::Ink),
                        tag: (default.as_deref() == Some(source.bundle_id()))
                            .then(|| cx.label("Your default", text::SMALL, Color::Ink2)),
                        line: Surface::new(cx.mtm, Fill::Separator, 0.0),
                        status: cx.paragraph("", text::SMALL, Color::Ink2),
                        button,
                        state: RefCell::new(State::initial(source, &settings, present)),
                        passwords: RefCell::new(Passwords::initial(kept(&settings, source))),
                        added: RefCell::new(ImportedCounts::default()),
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
                brief,
                view: Flipped::new(cx.mtm),
                card: Surface::new(cx.mtm, Fill::Bar, radius::ROW),
                intro: cx.paragraph(
                    "macOS asks you to choose the browser's folder, so tandem reads only what \
                     you allow. Cookies stay where they are.",
                    text::BODY,
                    Color::Ink2,
                ),
                rows,
                sidebar: checkbox(cx, "Add bookmark folders to Pinned"),
                with_passwords: checkbox(
                    cx,
                    "Bring saved passwords, filled in for you and never for an agent",
                ),
                none: cx.paragraph(
                    "No other browser found on this Mac.",
                    text::BODY,
                    Color::Ink2,
                ),
                help: cx.paragraph(FULL_DISK_ACCESS_HELP, text::SMALL, Color::Ink2),
                open_settings,
            }
        });
        this.view.addSubview(&this.card);
        this.view.addSubview(&this.intro);
        this.view.addSubview(&this.sidebar);
        let weak = Rc::downgrade(&this);
        cx.on_action(&this.sidebar, move || {
            if let Some(this) = weak.upgrade() {
                let on = this.sidebar.state() == NSControlStateValueOn;
                this.cx.prefs.update(|s| s.import.add_to_sidebar = on);
            }
        });
        this.view.addSubview(&this.with_passwords);
        let weak = Rc::downgrade(&this);
        cx.on_action(&this.with_passwords, move || {
            if let Some(this) = weak.upgrade() {
                let on = this.with_passwords.state() == NSControlStateValueOn;
                this.cx.prefs.update(|s| s.import.with_passwords = on);
                this.render();
                this.cx.relayout();
            }
        });
        this.view.addSubview(&this.none);
        for row in &this.rows {
            this.view.addSubview(&row.line);
            if let Some(tag) = &row.tag {
                this.view.addSubview(tag);
            }
            this.view.addSubview(&row.icon);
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

    /// Whether an import from `source` brings its passwords: the app keeps passwords,
    /// the checkbox is on and tandem can read that browser's.
    fn brings_passwords(&self, source: Source) -> bool {
        tandem_import::can_import_passwords(source)
            && self.cx.prefs.passwords_hook().is_some()
            && self.cx.prefs.get().import.with_passwords
    }

    fn start(self: &Rc<Self>, source: Source) {
        let Some(row) = self.row(source) else { return };
        let passwords = self.brings_passwords(source) && row.passwords.borrow().can_start();
        // After a finished import, or one that found nothing, only passwords are left.
        let rest =
            row.state.borrow().can_start() && !(passwords && *row.state.borrow() == State::Empty);
        let reads = match (rest, passwords) {
            (true, false) => Reads::BookmarksAndHistory,
            (true, true) => Reads::Everything,
            (false, true) => Reads::Passwords,
            (false, false) => return,
        };
        match import_access::ask(self.cx.mtm, source, &self.cx.home, reads) {
            Access::Granted => {}
            Access::Cancelled => return,
            Access::WrongFolder if rest => {
                self.set_state(source, State::WrongFolder);
                return;
            }
            Access::WrongFolder => {
                self.set_passwords(source, Passwords::Failed);
                return;
            }
        }
        if !rest {
            self.start_passwords(source);
            return;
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
                    let read = this.row(source).is_some_and(|r| {
                        matches!(*r.state.borrow(), State::Done(_) | State::Empty)
                    });
                    if passwords && read {
                        this.start_passwords(source);
                    }
                }
            },
        );
    }

    fn set_passwords(&self, source: Source, passwords: Passwords) {
        if let Some(row) = self.row(source) {
            *row.passwords.borrow_mut() = passwords;
        }
        self.render();
        self.cx.relayout();
    }

    /// Reads the passwords and adds them. The folder was allowed already.
    fn start_passwords(self: &Rc<Self>, source: Source) {
        let Some(hook) = self.cx.prefs.passwords_hook() else {
            return;
        };
        self.set_passwords(source, Passwords::Running);
        let home = self.cx.home.clone();
        let weak = Rc::downgrade(self);
        main_queue::spawn(
            "tandem-import-passwords",
            move || import_passwords::run(source, &home, &hook),
            move |passwords: Passwords| {
                let Some(this) = weak.upgrade() else { return };
                if let Some(added) = passwords.imported() {
                    this.cx.prefs.update(|s| {
                        if let Some(mut done) = record(&s.import, source) {
                            done.passwords = Some(added);
                            set_record(&mut s.import, source, done);
                        }
                    });
                }
                this.set_passwords(source, passwords);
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
                    passwords: None,
                };
                self.cx
                    .prefs
                    .update(|s| set_record(&mut s.import, source, record));
                if self.cx.prefs.get().import.add_to_sidebar {
                    let setup = ImportSetup::from_import(&data);
                    let added = self.cx.prefs.add_import(&setup);
                    if let Some(row) = self.row(source) {
                        *row.added.borrow_mut() = added;
                    }
                }
                self.cx.imported();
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
        self.intro.setHidden(self.brief);
        self.sidebar.setHidden(self.brief);
        let mut y = if self.brief {
            0.0
        } else {
            place_text(&self.intro, 0.0, 0.0, BODY_WIDTH) + space::S12
        };
        let import = self.cx.prefs.get().import;
        let keeps_passwords = self.cx.prefs.passwords_hook().is_some();
        self.with_passwords.setHidden(!keeps_passwords);
        for (checkbox, on, shown) in [
            (&self.sidebar, import.add_to_sidebar, !self.brief),
            (&self.with_passwords, import.with_passwords, keeps_passwords),
        ] {
            if !shown {
                continue;
            }
            checkbox.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            checkbox.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(BODY_WIDTH, text::BODY.line),
            ));
            y += text::BODY.line + space::S8;
        }
        if y > 0.0 {
            y += space::S8;
        }
        // In the welcome the rows sit in a card, inset from its edges.
        let (inset, pad) = if self.brief {
            (space::S16, space::S12)
        } else {
            (0.0, 0.0)
        };
        let top = y;
        let mut blocked = false;
        let mut any = false;
        for row in &self.rows {
            let state = row.state.borrow();
            // Only browsers on this Mac, or imported from before, get a row.
            let shown = *state != State::Missing;
            row.icon.setHidden(!shown || row.icon.image().is_none());
            row.name.setHidden(!shown);
            row.status.setHidden(!shown);
            row.button.setHidden(!shown);
            row.line.setHidden(!shown || !self.brief || !any);
            if !shown {
                continue;
            }
            any = true;
            row.line.setFrame(NSRect::new(
                NSPoint::new(inset, y),
                NSSize::new(BODY_WIDTH - 2.0 * inset, HAIRLINE),
            ));
            y += pad;
            let passwords = row.passwords.borrow();
            let brings = self.brings_passwords(row.source);
            let (mut line, tint) = state.line(row.source, brings && passwords.can_start());
            if let Some(added) = added_line(*row.added.borrow()) {
                line = format!("{line} {added}");
            }
            if let Some(more) = passwords.line(row.source) {
                line = format!("{line} {more}");
            }
            let (title, enabled) = button(&state, brings.then_some(&*passwords));
            set_text(&row.status, &line);
            row.status.setTextColor(Some(&color(tint)));
            row.button.setTitle(&NSString::from_str(title));
            row.button.setEnabled(enabled);
            blocked |= *state == State::Blocked;

            let button_width = place_right(&row.button, y + space::S4, CONTROL_HEIGHT) + inset;
            row.button
                .setFrameOrigin(NSPoint::new(BODY_WIDTH - button_width, y + space::S4));
            // Every row's words start in one column, icon or not.
            let left = inset + settings::IMPORT_ICON + space::S12;
            let text_width = BODY_WIDTH - left - button_width - space::S16;
            if let Some(tag) = &row.tag {
                let name = style::text_width(&row.name).ceil() + space::S8;
                tag.setFrame(NSRect::new(
                    NSPoint::new(left + name, y + (text::BODY.line - text::SMALL.line)),
                    NSSize::new((text_width - name).max(0.0), text::SMALL.line),
                ));
            }
            row.name.setFrame(NSRect::new(
                NSPoint::new(left, y),
                NSSize::new(text_width, text::BODY.line),
            ));
            let status = place_text(&row.status, left, y + text::BODY.line, text_width)
                .max(text::SMALL.line);
            // The icon sits centred on the name and the line under it.
            let icon_top = ((text::BODY.line + status - settings::IMPORT_ICON) / 2.0)
                .max(0.0)
                .round();
            row.icon.setFrame(NSRect::new(
                NSPoint::new(inset, y + icon_top),
                NSSize::new(settings::IMPORT_ICON, settings::IMPORT_ICON),
            ));
            y += text::BODY.line + status + space::S12;
        }
        self.card.setHidden(!self.brief || !any);
        self.card.setFrame(NSRect::new(
            NSPoint::new(0.0, top),
            NSSize::new(BODY_WIDTH, y - space::S12 + pad - top),
        ));
        if self.brief && any {
            y += pad;
        }
        self.none.setHidden(any);
        if !any {
            y += place_text(&self.none, 0.0, y, BODY_WIDTH) + space::S12;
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
            y += CONTROL_HEIGHT + space::S12;
        }
        self.view.set_height(y - space::S12);
    }
}

impl Section for ImportSection {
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
                done @ State::Done(_) => {
                    *state = done;
                    let mut passwords = row.passwords.borrow_mut();
                    if *passwords == Passwords::Ready {
                        *passwords = Passwords::initial(kept(&settings, row.source));
                    }
                }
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
    fn the_default_browser_comes_first() {
        let sources = default_first(Some(Source::Arc.bundle_id()));
        assert_eq!(sources.first(), Some(&Source::Arc));
        assert_eq!(sources.len(), Source::ALL.len());
        assert_eq!(default_first(None), Source::ALL, "unknown keeps the order");
    }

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
            passwords: None,
        };
        settings.import.chrome = Some(record);
        let done = State::initial(Source::Chrome, &settings, true);
        assert!(!done.can_start());
        assert_eq!(
            done.line(Source::Chrome, false).0,
            "Imported 1 bookmark and 3,400 pages."
        );
    }

    #[test]
    fn one_button_covers_the_passwords_too() {
        let done = State::Done(ImportRecord::default());
        assert_eq!(
            button(&State::Ready, Some(&Passwords::Ready)),
            ("Import", true)
        );
        // Bookmarks came over earlier, passwords did not.
        assert_eq!(
            button(&done, Some(&Passwords::Ready)),
            ("Add passwords", true)
        );
        assert_eq!(button(&done, Some(&Passwords::Denied)), ("Try again", true));
        assert_eq!(
            button(&done, Some(&Passwords::Running)),
            ("Imported", false)
        );
        assert_eq!(button(&done, Some(&Passwords::Empty)), ("Imported", false));
        assert_eq!(button(&done, None), ("Imported", false));
        // Passwords are left while the rest can still be tried again.
        assert_eq!(
            button(&State::Failed, Some(&Passwords::Ready)),
            ("Try again", true)
        );
    }

    #[test]
    fn blocked_safari_can_try_again() {
        assert!(State::Blocked.can_start());
        assert_eq!(State::Blocked.button_title(), "Try again");
        assert!(!State::Running.can_start());
        assert!(State::WrongFolder.can_start());
        assert_eq!(
            State::WrongFolder.line(Source::Chrome, true).0,
            "That wasn't the Chrome folder."
        );
    }
}
