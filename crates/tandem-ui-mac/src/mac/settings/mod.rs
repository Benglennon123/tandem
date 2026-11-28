//! The settings window, opened with Cmd+Comma.
//!
//! The window stacks sections top to bottom under a heading each. A section is a
//! type that implements [`Section`]: it builds one flipped view, sets its height, and
//! calls [`Cx::relayout`] when that height changes. To add one, write a module here
//! and add it to the list in [`SettingsWindow::new`].
//!
//! Settings are read from and written to [`tandem_settings::SettingsStore`]. Every
//! change is saved at once and passed to the app's change callback.

mod appearance;
mod default_browser;
mod import;
mod import_access;
mod import_sources;
mod rows;
mod search;
mod tabs;
mod welcome;

use std::cell::RefCell;

use std::path::PathBuf;
use std::rc::Rc;
pub use welcome::{EssentialPages, WelcomeHooks};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSControl, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use tandem_settings::{Settings, SettingsStore};

use super::style::{color, font, label};
use crate::model::browser::ImportedCounts;
use crate::model::import_setup::ImportSetup;
use crate::tokens::{Color, Face, TypeStyle, space, text};

/// Width of the settings window's content.
const WIDTH: f64 = 560.0;
/// Width of a section's body: the window less its side margins.
const BODY_WIDTH: f64 = WIDTH - 2.0 * space::S32;
/// Height of a heading line.
const HEADING_HEIGHT: f64 = text::HEADING.line;
/// Height of a native push button or pop-up button.
pub(super) const CONTROL_HEIGHT: f64 = 28.0;

/// One part of the settings window.
pub(super) trait Section {
    /// The heading shown above it.
    fn title(&self) -> &'static str;
    /// Its body. A flipped view whose frame height is the section's height.
    fn view(&self) -> &NSView;
    /// Re-reads anything that may have changed outside tandem. Runs each time the
    /// window is shown.
    fn refresh(&self) {}
}

/// The settings file and the app's change callback.
pub(super) struct Prefs {
    store: RefCell<SettingsStore>,
    on_change: Box<dyn Fn(&Settings)>,
    /// Adds an import's Pinned folders and Essentials to the window in use.
    on_import: RefCell<Option<ImportHook>>,
}

/// Adds an import's Pinned folders and Essentials to the window the human uses.
type ImportHook = Box<dyn Fn(&ImportSetup) -> ImportedCounts>;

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
}

/// What every section gets to build with.
pub(super) struct Cx {
    /// Proof we are on the main thread.
    pub(super) mtm: MainThreadMarker,
    /// The settings, shared by the settings window and the welcome.
    pub(super) prefs: Rc<Prefs>,
    /// The human's home folder, where other browsers keep their data.
    pub(super) home: PathBuf,
    /// tandem's profile folder.
    pub(super) profile: PathBuf,
    /// Targets for controls. Controls hold their target weakly, so they live here.
    actions: RefCell<Vec<Retained<Action>>>,
    /// Re-stacks the sections. Set once the window exists.
    relayout: RefCell<Option<Box<dyn Fn()>>>,
}

impl Cx {
    /// A context for one window. `prefs` may be shared with another window.
    fn new(mtm: MainThreadMarker, prefs: Rc<Prefs>, home: PathBuf, profile: PathBuf) -> Rc<Self> {
        Rc::new(Self {
            mtm,
            prefs,
            home,
            profile,
            actions: RefCell::new(Vec::new()),
            relayout: RefCell::new(None),
        })
    }

    /// Sets what [`Cx::relayout`] runs.
    fn set_relayout(&self, f: impl Fn() + 'static) {
        *self.relayout.borrow_mut() = Some(Box::new(f));
    }

    /// Re-stacks the sections after one changed height.
    pub(super) fn relayout(&self) {
        if let Some(f) = self.relayout.borrow().as_ref() {
            f();
        }
    }

    /// Calls `f` when `control` is used.
    pub(super) fn on_action(&self, control: &NSControl, f: impl Fn() + 'static) {
        let action = Action::new(self.mtm, Box::new(f));
        let target: &AnyObject = &action;
        // SAFETY: `perform:` takes one object argument, and the target lives in
        // `actions` for as long as the window.
        unsafe {
            control.setTarget(Some(target));
            control.setAction(Some(sel!(perform:)));
        }
        self.actions.borrow_mut().push(action);
    }

    /// A push button that calls `f`.
    pub(super) fn button(&self, title: &str, f: impl Fn() + 'static) -> Retained<NSButton> {
        // SAFETY: no target or action yet. `on_action` sets both.
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                None,
                None,
                self.mtm,
            )
        };
        button.setFont(Some(&font(self.mtm, text::BODY, Face::Ui)));
        self.on_action(&button, f);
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
        let field = NSTextField::wrappingLabelWithString(&NSString::from_str(s), self.mtm);
        field.setFont(Some(&font(self.mtm, style, Face::Ui)));
        field.setTextColor(Some(&color(tint)));
        field.setSelectable(false);
        field
    }
}

/// Places text at `y`, `width` wide, at the height it needs when wrapped to that
/// width. Returns the height used.
pub(super) fn place_text(field: &NSTextField, x: f64, y: f64, width: f64) -> f64 {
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
    pub(super) struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Flipped {
    /// An empty flipped view, so children lay out top down.
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(BODY_WIDTH, 0.0));
        // SAFETY: initWithFrame: is NSView's designated initializer.
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] }
    }

    /// Sets the height, keeping the width.
    pub(super) fn set_height(&self, height: f64) {
        self.setFrameSize(NSSize::new(BODY_WIDTH, height));
    }
}

struct Inner {
    cx: Rc<Cx>,
    window: Retained<NSWindow>,
    /// The welcome, once shown. Kept so its controls keep their targets.
    welcome: RefCell<Option<Rc<welcome::Welcome>>>,
    root: Retained<Flipped>,
    sections: Vec<(Retained<NSTextField>, Rc<dyn Section>)>,
}

impl Inner {
    fn layout(&self) {
        let mut y = space::S24;
        for (heading, section) in &self.sections {
            heading.setFrame(NSRect::new(
                NSPoint::new(space::S32, y),
                NSSize::new(BODY_WIDTH, HEADING_HEIGHT),
            ));
            y += HEADING_HEIGHT + space::S12;
            let body = section.view();
            let height = body.frame().size.height;
            body.setFrame(NSRect::new(
                NSPoint::new(space::S32, y),
                NSSize::new(BODY_WIDTH, height),
            ));
            y += height + space::S32;
        }
        let size = NSSize::new(WIDTH, y);
        self.root.setFrameSize(size);
        self.window.setContentSize(size);
    }
}

/// The settings window. Build it once and keep it. Closing only hides it.
pub struct SettingsWindow {
    inner: Rc<Inner>,
}

impl SettingsWindow {
    /// Builds the window, hidden.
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
        });
        let cx = Cx::new(mtm, prefs, home, profile);

        // Add new sections here, in the order they should appear.
        let sections: Vec<Rc<dyn Section>> = vec![
            appearance::AppearanceSection::new(&cx),
            search::SearchSection::new(&cx),
            tabs::TabsSection::new(&cx),
            default_browser::DefaultBrowserSection::new(&cx),
            import::ImportSection::new(&cx),
        ];

        let window = build_window(mtm, "Settings");
        let root = Flipped::new(mtm);
        let sections = sections
            .into_iter()
            .map(|section| {
                let heading = label(mtm, section.title(), text::HEADING, Face::Ui, Color::Ink);
                root.addSubview(&heading);
                root.addSubview(section.view());
                (heading, section)
            })
            .collect();
        window.setContentView(Some(&root));

        let inner = Rc::new(Inner {
            cx: Rc::clone(&cx),
            window,
            welcome: RefCell::new(None),
            root,
            sections,
        });
        let weak = Rc::downgrade(&inner);
        cx.set_relayout(move || {
            if let Some(inner) = weak.upgrade() {
                inner.layout();
            }
        });
        inner.layout();
        inner.window.center();
        Self { inner }
    }

    /// Shows the window and brings it to the front.
    pub fn show(&self) {
        for (_, section) in &self.inner.sections {
            section.refresh();
        }
        self.inner.layout();
        self.inner.window.makeKeyAndOrderFront(None);
    }

    /// Sets how an import reaches the window in use: its bookmark folders become
    /// Pinned folders and its favorites Essentials, when the human allows it.
    pub fn set_import_hook(&self, hook: impl Fn(&ImportSetup) -> ImportedCounts + 'static) {
        *self.inner.cx.prefs.on_import.borrow_mut() = Some(Box::new(hook));
    }

    /// A copy of the current settings.
    #[must_use]
    pub fn settings(&self) -> Settings {
        self.inner.cx.prefs.get()
    }

    /// True once the first-run welcome was shown.
    #[must_use]
    pub fn welcome_shown(&self) -> bool {
        self.inner.cx.prefs.get().welcome.shown
    }

    /// Shows the first-run welcome and records that it was shown, so it does not
    /// come back on the next launch even if it is closed early.
    /// Opening it again, from the menu, starts over in a fresh window.
    pub fn show_welcome(&self, hooks: WelcomeHooks) {
        if let Some(old) = self.inner.welcome.borrow_mut().take() {
            old.close();
        }
        let cx = &self.inner.cx;
        cx.prefs.update(|s| s.welcome.shown = true);
        let welcome = welcome::Welcome::new(
            Cx::new(
                cx.mtm,
                Rc::clone(&cx.prefs),
                cx.home.clone(),
                cx.profile.clone(),
            ),
            hooks,
        );
        welcome.show();
        *self.inner.welcome.borrow_mut() = Some(welcome);
    }
}

fn build_window(mtm: MainThreadMarker, title: &str) -> Retained<NSWindow> {
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, 400.0));
    // SAFETY: standard window initializer with valid arguments.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: the settings window keeps its own strong reference, so AppKit must not
    // release it on close.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(title));
    window.setBackgroundColor(Some(&color(Color::Paper)));
    window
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
