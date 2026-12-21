//! Settings and the first-run welcome, the two pages the chrome shows in place of
//! the web. Settings sit on the page sheet. The welcome covers the whole window.
//!
//! Settings open from the sidebar's gear, Cmd+Comma or the command bar. A list of panes runs down
//! the left and the pane you pick shows on the right. A pane's body is a type
//! that implements [`Section`]: it builds one flipped view, sets its height, and
//! calls [`Cx::relayout`] when that height changes. Most build their body as a
//! `form::Form`, cards of one row per setting, and a pane made of several
//! sections stacks them with `stack::Stack`. To add one, write a module here, add
//! a pane to `model::settings_page`, and build it in `page::section`.
//!
//! Settings are read from and written to [`tandem_settings::SettingsStore`]. Every
//! change is saved at once and passed to the app's change callback.

mod about;
mod account;
mod agents;
mod app_icon;
mod appearance;
mod default_browser;
mod form;
mod general;
mod import;
mod import_access;
mod import_passwords;
mod import_sources;
mod link_rules;
mod page;
mod passwords;
mod permissions;
mod preview;
mod privacy;
mod search;
mod shortcuts;
mod stack;
mod stage;
mod tabs;
mod tailors;
mod welcome;

pub use self::default_browser::is_default_browser;
pub(crate) use self::passwords::clear_clipboard;
pub use self::passwords::{LoginBook, OpenLogins, set_logins};
pub use self::permissions::open_system_settings;
pub use self::tailors::set_tailor_store;

use std::cell::RefCell;

use std::path::PathBuf;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSControl, NSTextField, NSView};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use tandem_connect::Setup;
use tandem_settings::{Settings, SettingsStore};

use super::CoverHost;
use super::style::{color, font, label};
use crate::model::browser::ImportedCounts;
use crate::model::import_setup::ImportSetup;
use crate::model::link_rules::LinkSpace;
use crate::model::settings_page::SettingsPane;
use crate::tokens::{Color, Face, TypeStyle, space, text};
pub(crate) use stage::{ButtonLook, ButtonViews, Stage, StageEvent, StageKey};

/// Width of a section's body.
const BODY_WIDTH: f64 = crate::model::settings_page::BODY;
/// Height of a native push button or pop-up button.
pub(crate) const CONTROL_HEIGHT: f64 = 28.0;

/// The body of one settings pane.
pub(super) trait Section {
    /// Its body. A flipped view whose frame height is the section's height.
    fn view(&self) -> &NSView;
    /// Re-reads anything that may have changed outside tandem. Runs each time its
    /// pane is shown.
    fn refresh(&self) {}
    /// Lays its body out again, for a section made of others. Runs before the
    /// page measures it.
    fn fit(&self) {}
}

/// The settings file and the app's change callback.
pub(super) struct Prefs {
    store: RefCell<SettingsStore>,
    on_change: Box<dyn Fn(&Settings)>,
    /// Adds an import's Pinned folders and Essentials to the window in use.
    on_import: RefCell<Option<ImportHook>>,
    /// Opens a page in a tab, such as the open source licenses.
    on_open: RefCell<Option<OpenHook>>,
    /// Lists the spaces a link rule can name.
    on_spaces: RefCell<Option<SpacesHook>>,
    /// Adds imported passwords to tandem's password store.
    on_passwords: RefCell<Option<PasswordsHook>>,
    /// Where agent apps are and what connects them, once the app said.
    agent_setup: RefCell<Option<Setup>>,
}

/// Adds imported passwords to tandem's password store and returns how many it took
/// and how many it already had, or `None` when it could not. Called off the main
/// thread, and may block.
pub(super) type PasswordsHook = std::sync::Arc<
    dyn Fn(Vec<tandem_import::SavedPassword>) -> Option<(usize, usize)> + Send + Sync,
>;

/// Adds an import's Pinned folders and Essentials to the window the human uses.
type ImportHook = Box<dyn Fn(&ImportSetup) -> ImportedCounts>;

/// Turns the settings page to a pane.
type GoTo = Box<dyn Fn(SettingsPane)>;

/// Lists the spaces a link rule can name.
type SpacesHook = Box<dyn Fn() -> Vec<LinkSpace>>;

/// Opens a page in a tab.
type OpenHook = Box<dyn Fn(&str)>;

impl Prefs {
    /// A copy of the current settings.
    pub(super) fn get(&self) -> Settings {
        self.store.borrow().get().clone()
    }

    /// Changes the settings, saves them and tells the app.
    pub(super) fn update(&self, f: impl FnOnce(&mut Settings)) {
        let result = self.store.borrow_mut().update(f);
        if let Err(error) = result {
            tracing::warn!(%error, "could not save settings");
        }
        let settings = self.get();
        (self.on_change)(&settings);
    }

    /// Adds an import to the window in use. Adds nothing before the app set a hook.
    pub(super) fn add_import(&self, setup: &ImportSetup) -> ImportedCounts {
        self.on_import
            .borrow()
            .as_ref()
            .map(|f| f(setup))
            .unwrap_or_default()
    }

    /// The hook that adds imported passwords, once the app set one.
    pub(super) fn passwords_hook(&self) -> Option<PasswordsHook> {
        self.on_passwords.borrow().clone()
    }

    /// The spaces a link rule can name. None before the app set a hook.
    pub(super) fn spaces(&self) -> Vec<LinkSpace> {
        self.on_spaces
            .borrow()
            .as_ref()
            .map(|f| f())
            .unwrap_or_default()
    }

    /// How to connect agent apps. Before the app said, there is no command to give them.
    pub(super) fn agent_setup(&self, home: &std::path::Path) -> Setup {
        self.agent_setup.borrow().clone().unwrap_or_else(|| Setup {
            env: tandem_connect::Env::new(home.to_owned()),
            bridge: Err(tandem_connect::BridgeProblem::Missing),
        })
    }

    /// Opens `url` in a tab. Opens nothing before the app set a hook.
    pub(super) fn open(&self, url: &str) {
        if let Some(f) = self.on_open.borrow().as_ref() {
            f(url);
        }
    }
}

/// What every section gets to build with.
pub(super) struct Cx {
    /// Proof we are on the main thread.
    pub(super) mtm: MainThreadMarker,
    /// The settings, shared by the settings page and the welcome.
    pub(super) prefs: Rc<Prefs>,
    /// The human's home folder, where other browsers keep their data.
    pub(super) home: PathBuf,
    /// tandem's profile folder.
    pub(super) profile: PathBuf,
    /// Targets for controls. Controls hold their target weakly, so they live here.
    actions: RefCell<Vec<Bound>>,
    /// Lays the page out again. Set once the page exists.
    relayout: RefCell<Option<Box<dyn Fn()>>>,
    /// Reads the pane showing again and lays the page out. Set by the settings page.
    reload: RefCell<Option<Box<dyn Fn()>>>,
    /// Leaves the page, as Done does. Set once the page exists.
    leave: RefCell<Option<Box<dyn Fn()>>>,
    /// Turns the page to another pane. Set by the settings page.
    go_to: RefCell<Option<GoTo>>,
    /// Runs after an import finished and merged into history. Set by the welcome.
    imported: RefCell<Option<Box<dyn Fn()>>>,
    /// The browser window the page covers, for site icons. `None` before one shows.
    host: Option<CoverHost>,
}

impl Cx {
    /// A context for one page. `prefs` may be shared with another page.
    fn new(
        mtm: MainThreadMarker,
        prefs: Rc<Prefs>,
        home: PathBuf,
        profile: PathBuf,
        host: Option<CoverHost>,
    ) -> Rc<Self> {
        Rc::new(Self {
            mtm,
            prefs,
            home,
            profile,
            actions: RefCell::new(Vec::new()),
            relayout: RefCell::new(None),
            reload: RefCell::new(None),
            leave: RefCell::new(None),
            go_to: RefCell::new(None),
            imported: RefCell::new(None),
            host,
        })
    }

    /// Sets what runs after an import finished, such as loading the welcome's
    /// Essentials while the human is still on the import step.
    fn set_imported(&self, f: impl Fn() + 'static) {
        *self.imported.borrow_mut() = Some(Box::new(f));
    }

    /// Asks for the icons of `pages` and calls `watcher` as each arrives.
    fn request_site_icons(&self, pages: &[String], watcher: &super::IconWatcher) {
        if let Some(host) = &self.host {
            host.request_site_icons(pages, watcher);
        }
    }

    /// The icon `url`'s site shows, once it has arrived.
    fn site_icon(&self, url: &str) -> Option<std::sync::Arc<[u8]>> {
        self.host.as_ref().and_then(|h| h.site_icon(url))
    }

    /// Tells the page an import finished and its history is merged.
    pub(super) fn imported(&self) {
        if let Some(f) = self.imported.borrow().as_ref() {
            f();
        }
    }

    /// Sets what [`Cx::open_page`] runs to leave the page first.
    fn set_leave(&self, f: impl Fn() + 'static) {
        *self.leave.borrow_mut() = Some(Box::new(f));
    }

    /// Sets what [`Cx::go_to`] runs.
    fn set_go_to(&self, f: impl Fn(SettingsPane) + 'static) {
        *self.go_to.borrow_mut() = Some(Box::new(f));
    }

    /// Turns the settings page to `pane`. Nothing in the welcome, which has no panes.
    pub(super) fn go_to(&self, pane: SettingsPane) {
        if let Some(f) = self.go_to.borrow().as_ref() {
            f(pane);
        }
    }

    /// Leaves the page and opens `url` in a tab, so the tab shows.
    pub(super) fn open_page(&self, url: &str) {
        if let Some(f) = self.leave.borrow().as_ref() {
            f();
        }
        self.prefs.open(url);
    }

    /// Sets what [`Cx::reload`] runs.
    fn set_reload(&self, f: impl Fn() + 'static) {
        *self.reload.borrow_mut() = Some(Box::new(f));
    }

    /// Reads the pane showing again after a change that shows or hides part of it.
    /// Only lays the page out where there are no panes, as in the welcome.
    pub(super) fn reload(&self) {
        match self.reload.borrow().as_ref() {
            Some(f) => f(),
            None => self.relayout(),
        }
    }

    /// Sets what [`Cx::relayout`] runs.
    fn set_relayout(&self, f: impl Fn() + 'static) {
        *self.relayout.borrow_mut() = Some(Box::new(f));
    }

    /// Lays the page out again after a section changed height.
    pub(super) fn relayout(&self) {
        if let Some(f) = self.relayout.borrow().as_ref() {
            f();
        }
    }

    /// Calls `f` when `control` is used.
    pub(super) fn on_action(&self, control: &NSControl, f: impl Fn() + 'static) {
        self.actions.borrow_mut().push(bind(self.mtm, control, f));
    }

    /// A push button that calls `f`.
    pub(super) fn button(&self, title: &str, f: impl Fn() + 'static) -> Retained<NSButton> {
        let (button, action) = push_button(self.mtm, title, f);
        self.actions.borrow_mut().push(action);
        button
    }

    /// A single-line label.
    pub(super) fn label(&self, s: &str, style: TypeStyle, tint: Color) -> Retained<NSTextField> {
        label(self.mtm, s, style, Face::Ui, tint)
    }

    /// A label that wraps at `width`.
    pub(super) fn paragraph(
        &self,
        s: &str,
        style: TypeStyle,
        tint: Color,
    ) -> Retained<NSTextField> {
        paragraph(self.mtm, s, style, tint)
    }
}

/// What a control calls when used. Whoever binds it keeps it, since the control
/// holds its target weakly.
pub(crate) type Bound = Retained<NSObject>;

/// Makes `control` call `f` when used. Keep the result as long as the control.
pub(crate) fn bind(mtm: MainThreadMarker, control: &NSControl, f: impl Fn() + 'static) -> Bound {
    let action = Action::new(mtm, Box::new(f));
    let target: &AnyObject = &action;
    // SAFETY: `perform:` takes one object argument, and the caller keeps the
    // target for as long as the control.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(sel!(perform:)));
    }
    Retained::into_super(action)
}

/// A native push button that calls `f`, and the target to keep with it.
pub(crate) fn push_button(
    mtm: MainThreadMarker,
    title: &str,
    f: impl Fn() + 'static,
) -> (Retained<NSButton>, Bound) {
    // SAFETY: no target or action yet. `bind` sets both.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(&NSString::from_str(title), None, None, mtm)
    };
    button.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
    let action = bind(mtm, &button, f);
    (button, action)
}

/// A label that wraps once placed with [`place_text`].
pub(crate) fn paragraph(
    mtm: MainThreadMarker,
    s: &str,
    style: TypeStyle,
    tint: Color,
) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(s), mtm);
    field.setFont(Some(&font(mtm, style, Face::Ui)));
    field.setTextColor(Some(&color(tint)));
    field.setSelectable(false);
    field
}

/// Places text at `y`, `width` wide, at the height it needs when wrapped to that
/// width. Returns the height used.
pub(crate) fn place_text(field: &NSTextField, x: f64, y: f64, width: f64) -> f64 {
    field.setPreferredMaxLayoutWidth(width);
    let height = field.intrinsicContentSize().height.ceil();
    field.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
    height
}

/// Places a control at `y` with a fixed height and its natural width, right aligned.
pub(super) fn place_right(view: &NSView, y: f64, height: f64) -> f64 {
    let width = view.fittingSize().width.ceil().max(space::S48 * 2.0);
    view.setFrame(NSRect::new(
        NSPoint::new(BODY_WIDTH - width, y),
        NSSize::new(width, height),
    ));
    width
}

/// Formats a count with thousands separators, such as `3,400`.
pub(super) fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `n` and the right form of `one` or `many`, such as `1 bookmark` or `3 pages`.
pub(super) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

/// Instance variables of [`Action`].
struct ActionIvars {
    f: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. `perform:` matches the control action
    // signature, and the class is main thread only.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemSettingsAction"]
    #[ivars = ActionIvars]
    struct Action;

    impl Action {
        #[unsafe(method(perform:))]
        fn perform(&self, _sender: Option<&AnyObject>) {
            (self.ivars().f)();
        }
    }

    unsafe impl NSObjectProtocol for Action {}
);

impl Action {
    fn new(mtm: MainThreadMarker, f: Box<dyn Fn()>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ActionIvars { f });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    // SAFETY: NSView may be subclassed. We only override isFlipped.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemSettingsView"]
    pub(crate) struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Flipped {
    /// An empty flipped view, so children lay out top down.
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(BODY_WIDTH, 0.0));
        // SAFETY: initWithFrame: is NSView's designated initializer.
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] }
    }

    /// Sets the height, keeping the width.
    pub(crate) fn set_height(&self, height: f64) {
        self.setFrameSize(NSSize::new(BODY_WIDTH, height));
    }
}

/// Settings and the welcome. Build it once and keep it. Each opens as a page
/// over a browser window, one at a time.
pub struct SettingsUi {
    cx: Rc<Cx>,
    /// The settings page, while it shows. Kept so its controls keep their targets.
    page: RefCell<Option<Rc<page::SettingsPage>>>,
    /// The pane settings open on, the one shown last.
    pane: std::cell::Cell<SettingsPane>,
    /// The welcome, once shown. Kept so its controls keep their targets.
    welcome: RefCell<Option<Rc<welcome::Welcome>>>,
}

impl SettingsUi {
    /// Loads nothing on screen yet.
    ///
    /// `store` is the settings file. `home` is where other browsers keep their data and
    /// `profile` is tandem's profile folder, used by import. `on_change` runs after
    /// every saved change.
    #[must_use]
    pub fn new(
        mtm: MainThreadMarker,
        store: SettingsStore,
        home: PathBuf,
        profile: PathBuf,
        on_change: impl Fn(&Settings) + 'static,
    ) -> Self {
        let prefs = Rc::new(Prefs {
            store: RefCell::new(store),
            on_change: Box::new(on_change),
            on_import: RefCell::new(None),
            on_open: RefCell::new(None),
            on_spaces: RefCell::new(None),
            on_passwords: RefCell::new(None),
            agent_setup: RefCell::new(None),
        });
        Self {
            cx: Cx::new(mtm, prefs, home, profile, None),
            page: RefCell::new(None),
            pane: std::cell::Cell::new(SettingsPane::default()),
            welcome: RefCell::new(None),
        }
    }

    /// A fresh context on the shared settings, for one page.
    fn page_cx(&self, host: &CoverHost) -> Rc<Cx> {
        let cx = &self.cx;
        Cx::new(
            cx.mtm,
            Rc::clone(&cx.prefs),
            cx.home.clone(),
            cx.profile.clone(),
            Some(host.clone()),
        )
    }

    /// Takes the settings page and the welcome out of whatever window they cover.
    fn close_pages(&self) {
        if let Some(old) = self.page.borrow_mut().take() {
            self.pane.set(old.pane());
            old.close();
        }
        if let Some(old) = self.welcome.borrow_mut().take() {
            old.close();
        }
    }

    /// Shows settings on the page sheet of the window `host` reaches, on the pane shown
    /// last. Leaves any other settings or welcome page first.
    pub fn show(&self, host: CoverHost) {
        if self.page.borrow().as_ref().is_some_and(|p| p.covers(&host)) {
            return;
        }
        self.close_pages();
        let page = page::SettingsPage::new(self.page_cx(&host), host);
        page.show(self.pane.get());
        *self.page.borrow_mut() = Some(page);
        tracing::info!("settings shown");
    }

    /// Shows settings on `pane`, as [`Self::show`] does, or turns an open page to it.
    pub fn show_pane(&self, host: CoverHost, pane: SettingsPane) {
        if let Some(page) = self.page.borrow().as_ref().filter(|p| p.covers(&host)) {
            page.go_to(pane);
            return;
        }
        self.pane.set(pane);
        self.show(host);
    }

    /// Reads the pane showing again, if settings are open, after a change made
    /// elsewhere, such as a tailor approved on its page.
    pub fn refresh(&self) {
        if let Some(page) = self.page.borrow().as_ref() {
            page.refresh();
        }
    }

    /// Sets how an import reaches the window in use: its bookmark folders become
    /// Pinned folders and its favorites Essentials, when the human allows it.
    pub fn set_import_hook(&self, hook: impl Fn(&ImportSetup) -> ImportedCounts + 'static) {
        *self.cx.prefs.on_import.borrow_mut() = Some(Box::new(hook));
    }

    /// Sets how imported passwords reach tandem's password store.
    pub fn set_passwords_hook(
        &self,
        hook: impl Fn(Vec<tandem_import::SavedPassword>) -> Option<(usize, usize)>
        + Send
        + Sync
        + 'static,
    ) {
        *self.cx.prefs.on_passwords.borrow_mut() = Some(std::sync::Arc::new(hook));
    }

    /// Sets how settings list the spaces a link rule can name.
    pub fn set_spaces_hook(&self, hook: impl Fn() -> Vec<LinkSpace> + 'static) {
        *self.cx.prefs.on_spaces.borrow_mut() = Some(Box::new(hook));
    }

    /// Sets how the welcome connects agent apps.
    pub fn set_agent_setup(&self, setup: Setup) {
        *self.cx.prefs.agent_setup.borrow_mut() = Some(setup);
    }

    /// Sets how settings open a page in a tab, such as the open source licenses.
    pub fn set_open_hook(&self, hook: impl Fn(&str) + 'static) {
        *self.cx.prefs.on_open.borrow_mut() = Some(Box::new(hook));
    }

    /// Changes the settings from outside the settings page, such as a web panel
    /// the human added. Saves them and tells the app, as a change on the page does.
    pub fn update(&self, f: impl FnOnce(&mut Settings)) {
        self.cx.prefs.update(f);
    }

    /// True when the first-run welcome should open at launch: it was never shown,
    /// or tandem quit while it was open.
    #[must_use]
    pub fn welcome_pending(&self) -> bool {
        let welcome = self.cx.prefs.get().welcome;
        !welcome.shown || welcome.resume.is_some()
    }

    /// Shows the welcome where it was when tandem quit, or from the start if it
    /// was never shown. It records that it was shown, so it does not come back on
    /// the next launch once it is finished or skipped. Allowing screen recording makes macOS restart tandem, and
    /// this brings the human back to the step they were on.
    pub fn resume_welcome(&self, host: CoverHost) {
        // Read first: leaving an open welcome clears where it was.
        let resume = self.cx.prefs.get().welcome.resume;
        self.close_pages();
        self.cx.prefs.update(|s| s.welcome.shown = true);
        self.open_welcome(host, resume);
    }

    fn open_welcome(&self, host: CoverHost, resume: Option<tandem_settings::WelcomeResume>) {
        let welcome = welcome::Welcome::new(self.page_cx(&host), host);
        welcome.show(resume);
        *self.welcome.borrow_mut() = Some(welcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_well() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(3400), "3,400");
        assert_eq!(count(1_234_567), "1,234,567");
        assert_eq!(plural(1, "bookmark", "bookmarks"), "1 bookmark");
        assert_eq!(plural(2, "page", "pages"), "2 pages");
    }
}
