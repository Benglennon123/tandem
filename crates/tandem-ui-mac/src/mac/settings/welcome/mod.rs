//! The first-run welcome window: import, Essentials, search and default browser.
//!
//! The steps and their words are `model::welcome`. Import, search and the default
//! browser reuse the settings sections, sharing the settings window's [`Prefs`], so
//! a choice made here shows in Settings too. The Essentials step is its own picker.
//!
//! [`Prefs`]: super::Prefs

mod essentials;

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, WIDTH, build_window, place_text};
use crate::mac::style::{label, set_text};
use crate::model::welcome::WelcomeStep;
use crate::tokens::{Color, Face, space, text};

/// The window never gets shorter than this, so steps do not jump in size.
const MIN_HEIGHT: f64 = 460.0;

/// Pages to add as Essentials, as URL and title.
pub type EssentialPages = Vec<(String, String)>;

/// What the welcome needs from the app.
pub struct WelcomeHooks {
    /// The URLs of the Essentials the human has now, so they are not suggested.
    pub essentials: Box<dyn Fn() -> Vec<String>>,
    /// Adds Essentials, as URL and title, to the window the human uses.
    pub add_essentials: Box<dyn Fn(EssentialPages)>,
}

/// The welcome window.
pub(super) struct Welcome {
    /// Holds the targets of the buttons, which hold them only weakly.
    _cx: Rc<Cx>,
    window: Retained<NSWindow>,
    root: Retained<Flipped>,
    step: Cell<WelcomeStep>,
    progress: Retained<NSTextField>,
    title: Retained<NSTextField>,
    subtitle: Retained<NSTextField>,
    import: Rc<dyn Section>,
    essentials: Rc<essentials::EssentialsPicker>,
    search: Rc<dyn Section>,
    default_browser: Rc<dyn Section>,
    back: Retained<NSButton>,
    next: Retained<NSButton>,
    hooks: WelcomeHooks,
}

impl Welcome {
    pub(super) fn new(cx: Rc<Cx>, hooks: WelcomeHooks) -> Rc<Self> {
        let mtm = cx.mtm;
        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let (w_back, w_next) = (weak.clone(), weak.clone());
            let title = label(mtm, "", text::DISPLAY, Face::Display, Color::Ink);
            let next = cx.button("", move || {
                if let Some(this) = w_next.upgrade() {
                    this.go_next();
                }
            });
            next.setKeyEquivalent(&NSString::from_str("\r"));
            Self {
                window: build_window(mtm, "Welcome"),
                root: Flipped::new(mtm),
                step: Cell::new(WelcomeStep::Hello),
                progress: cx.label("", text::CAPTION, Color::Ink3),
                title,
                subtitle: cx.paragraph("", text::BODY, Color::Ink2),
                import: super::import::ImportSection::new(&cx),
                essentials: essentials::EssentialsPicker::new(&cx),
                search: super::search::SearchSection::new(&cx),
                default_browser: super::default_browser::DefaultBrowserSection::new(&cx),
                back: cx.button("Back", move || {
                    if let Some(this) = w_back.upgrade() {
                        this.go_back();
                    }
                }),
                next,
                hooks,
                _cx: Rc::clone(&cx),
            }
        });
        for view in [
            &*this.progress as &NSView,
            &*this.title,
            &*this.subtitle,
            this.import.view(),
            this.essentials.view(),
            this.search.view(),
            this.default_browser.view(),
            &*this.back,
            &*this.next,
        ] {
            this.root.addSubview(view);
        }
        this.window.setContentView(Some(&this.root));
        let weak = Rc::downgrade(&this);
        cx.set_relayout(move || {
            if let Some(this) = weak.upgrade() {
                this.layout();
            }
        });
        this
    }

    /// Shows the window on its first step.
    pub(super) fn show(&self) {
        self.go_to(WelcomeStep::Hello);
        self.window.center();
        self.window.makeKeyAndOrderFront(None);
    }

    /// Closes the window without adding anything.
    pub(super) fn close(&self) {
        self.window.close();
    }

    fn body(&self, step: WelcomeStep) -> Option<&NSView> {
        match step {
            WelcomeStep::Hello => None,
            WelcomeStep::Import => Some(self.import.view()),
            WelcomeStep::Essentials => Some(self.essentials.view()),
            WelcomeStep::Search => Some(self.search.view()),
            WelcomeStep::DefaultBrowser => Some(self.default_browser.view()),
        }
    }

    fn go_to(&self, step: WelcomeStep) {
        self.step.set(step);
        match step {
            WelcomeStep::Import => self.import.refresh(),
            WelcomeStep::Essentials => self.essentials.load((self.hooks.essentials)()),
            WelcomeStep::Search => self.search.refresh(),
            WelcomeStep::DefaultBrowser => self.default_browser.refresh(),
            WelcomeStep::Hello => {}
        }
        set_text(&self.progress, &step.progress());
        set_text(&self.title, step.title());
        set_text(&self.subtitle, step.subtitle());
        self.next.setTitle(&NSString::from_str(step.next_label()));
        self.back.setHidden(step.back().is_none());
        for other in WelcomeStep::ALL {
            if let Some(view) = self.body(other) {
                view.setHidden(other != step);
            }
        }
        self.layout();
    }

    fn go_back(&self) {
        if let Some(step) = self.step.get().back() {
            self.go_to(step);
        }
    }

    fn go_next(&self) {
        match self.step.get().next() {
            Some(step) => self.go_to(step),
            None => self.finish(),
        }
    }

    /// Adds the chosen Essentials and closes.
    fn finish(&self) {
        let chosen = self.essentials.chosen();
        if !chosen.is_empty() {
            tracing::info!(count = chosen.len(), "welcome added essentials");
            (self.hooks.add_essentials)(chosen);
        }
        self.window.close();
    }

    fn layout(&self) {
        let x = space::S32;
        let mut y = space::S48;
        let step = self.step.get();
        let has_progress = !step.progress().is_empty();
        self.progress.setHidden(!has_progress);
        if has_progress {
            self.progress.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(BODY_WIDTH, text::CAPTION.line),
            ));
            y += text::CAPTION.line + space::S8;
        }
        y += place_text(&self.title, x, y, BODY_WIDTH) + space::S8;
        y += place_text(&self.subtitle, x, y, BODY_WIDTH) + space::S32;
        if let Some(body) = self.body(step) {
            let height = body.frame().size.height;
            body.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(BODY_WIDTH, height),
            ));
            y += height + space::S32;
        }
        let height = (y + CONTROL_HEIGHT + space::S32).max(MIN_HEIGHT);
        let footer = height - space::S32 - CONTROL_HEIGHT;
        let next_width = self.next.fittingSize().width.ceil().max(space::S48 * 2.0);
        self.next.setFrame(NSRect::new(
            NSPoint::new(WIDTH - space::S32 - next_width, footer),
            NSSize::new(next_width, CONTROL_HEIGHT),
        ));
        let back_width = self.back.fittingSize().width.ceil().max(space::S48 * 2.0);
        self.back.setFrame(NSRect::new(
            NSPoint::new(x, footer),
            NSSize::new(back_width, CONTROL_HEIGHT),
        ));
        let size = NSSize::new(WIDTH, height);
        self.root.setFrameSize(size);
        self.window.setContentSize(size);
    }
}
