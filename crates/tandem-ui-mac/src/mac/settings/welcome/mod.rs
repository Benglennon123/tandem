//! The first-run welcome: the telemetry switches, import, Essentials, search,
//! permissions, default browser and agents, full bleed inside the browser window.
//!
//! The steps, their words, the layout and the motion are `model::welcome`. Import,
//! search, permissions and the default browser reuse the settings sections, sharing the settings
//! page's [`Prefs`], so a choice made here shows in Settings too. The Essentials
//! step is its own picker, and the agents step shows what the agents page does. `mac::controller::cover` hosts the view in the window.
//!
//! [`Prefs`]: super::Prefs

mod agents;
mod essentials;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_settings::WelcomeResume;

use super::stage::{ButtonLook, ButtonViews, Stage, StageEvent, StageKey};
use super::{Cx, Flipped, Section};
use crate::mac::style::{animate, animate_eased, color, font, ns_rect, reduce_motion, set_text};
use crate::mac::views::{Fill, Surface};
use crate::mac::{CoverHost, CoverMode};
use crate::model::layout::Rect;
use crate::model::welcome::{
    PROGRESS_HEIGHT, SKIP_LABEL, Transition, WelcomeFlow, WelcomeHeights, WelcomeLayout,
    WelcomeStep,
};
use crate::tokens::motion::Ease;
use crate::tokens::{Color, Face, TypeStyle, Weight, space, text};

/// The welcome, while it covers a browser window.
pub(super) struct Welcome {
    /// Holds the targets of the sections' controls, which hold them only weakly.
    cx: Rc<Cx>,
    host: CoverHost,
    stage: Retained<Stage>,
    /// Everything that changes with the step. It fades and slides as one.
    content: Retained<Flipped>,
    flow: Cell<WelcomeFlow>,
    /// Set once the welcome has left the window.
    done: Cell<bool>,
    /// Essentials picked before tandem quit, kept until the Essentials step shows again.
    carried: RefCell<Vec<(String, String)>>,
    progress: Retained<NSTextField>,
    track: Retained<Surface>,
    bar: Retained<Surface>,
    title: Retained<NSTextField>,
    subtitle: Retained<NSTextField>,
    privacy: Rc<dyn Section>,
    import: Rc<dyn Section>,
    essentials: Rc<essentials::EssentialsPicker>,
    search: Rc<dyn Section>,
    permissions: Rc<dyn Section>,
    default_browser: Rc<dyn Section>,
    agents: Rc<dyn Section>,
    skip: ButtonViews,
    back: ButtonViews,
    next: ButtonViews,
}

/// The button that moves on, or finishes on the last step. Return does the same.
const NEXT: usize = 0;
/// The quiet button that goes back a step.
const BACK: usize = 1;
/// The quiet button that leaves. Escape does the same.
const SKIP: usize = 2;
/// The first Essentials tile. Tile `i` is `TILE + i`.
const TILE: usize = 100;

/// A label that wraps, in any face.
fn paragraph(
    mtm: MainThreadMarker,
    style: TypeStyle,
    face: Face,
    tint: Color,
) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
    field.setFont(Some(&font(mtm, style, face)));
    field.setTextColor(Some(&color(tint)));
    field.setSelectable(false);
    field
}

/// The height `field` needs when wrapped to `width`.
fn measure(field: &NSTextField, width: f64) -> f64 {
    field.setPreferredMaxLayoutWidth(width);
    field.intrinsicContentSize().height.ceil()
}

impl Welcome {
    pub(super) fn new(cx: Rc<Cx>, host: CoverHost) -> Rc<Self> {
        let mtm = cx.mtm;
        let stage = Stage::new(mtm, Fill::Paper);
        let content = Flipped::new(mtm);
        let track = Surface::new(mtm, Fill::Separator, PROGRESS_HEIGHT / 2.0);
        let bar = Surface::new(mtm, Fill::Status(Color::Ink), PROGRESS_HEIGHT / 2.0);
        let subtitle_style = TypeStyle {
            weight: Weight::Regular,
            ..text::HEADING
        };
        let this = Rc::new(Self {
            progress: cx.label("", text::CAPTION, Color::Ink2),
            skip: stage.button(mtm, SKIP, ButtonLook::Quiet, &stage),
            back: stage.button(mtm, BACK, ButtonLook::Quiet, &content),
            next: stage.button(mtm, NEXT, ButtonLook::Filled, &content),
            title: paragraph(mtm, text::HERO, Face::Display, Color::Ink),
            subtitle: paragraph(mtm, subtitle_style, Face::Ui, Color::Ink2),
            privacy: super::privacy::PrivacySection::compact(&cx),
            import: super::import::ImportSection::new(&cx),
            essentials: essentials::EssentialsPicker::new(&cx, host.clone()),
            search: super::search::SearchSection::new(&cx),
            permissions: super::permissions::PermissionsSection::new(&cx),
            default_browser: super::default_browser::DefaultBrowserSection::new(&cx),
            agents: agents::AgentsSection::new(&cx),
            flow: Cell::new(WelcomeFlow::new()),
            done: Cell::new(false),
            carried: RefCell::new(Vec::new()),
            track,
            bar,
            content,
            stage,
            host,
            cx: Rc::clone(&cx),
        });
        set_text(&this.skip.name, SKIP_LABEL);
        set_text(&this.back.name, "Back");
        for view in [&*this.progress as &NSView, &*this.track, &*this.bar] {
            this.stage.addSubview(view);
        }
        for view in [
            &*this.title as &NSView,
            &*this.subtitle,
            this.privacy.view(),
            this.import.view(),
            this.essentials.view(),
            this.search.view(),
            this.permissions.view(),
            this.default_browser.view(),
            this.agents.view(),
        ] {
            this.content.addSubview(view);
        }
        // Above the progress row's views, below the buttons it already holds.
        this.stage.addSubview(&this.content);
        this.stage.addSubview(&this.skip.tile);

        let weak = Rc::downgrade(&this);
        cx.set_relayout(move || {
            if let Some(this) = weak.upgrade() {
                this.layout();
            }
        });
        // Suggestions and their icons start loading as soon as an import lands,
        // so the Essentials step is ready when the human gets there.
        let weak: Weak<Self> = Rc::downgrade(&this);
        cx.set_imported(move || {
            if let Some(this) = weak.upgrade() {
                this.essentials.load(this.host.essential_urls());
            }
        });
        let weak: Weak<Self> = Rc::downgrade(&this);
        this.stage.on_event(move |event| {
            let Some(this) = weak.upgrade() else { return };
            match event {
                StageEvent::Resized => this.layout(),
                StageEvent::Pressed(NEXT) | StageEvent::Key(StageKey::Return) => this.go_next(),
                StageEvent::Pressed(BACK) => this.go_back(),
                StageEvent::Pressed(SKIP) | StageEvent::Key(StageKey::Escape) => this.skip(),
                StageEvent::Pressed(id) if id >= TILE => this.essentials.toggle(id - TILE),
                StageEvent::Pressed(_) | StageEvent::Key(_) => {}
            }
        });
        this
    }

    /// Covers the window on the first step, or where `resume` left off.
    pub(super) fn show(&self, resume: Option<WelcomeResume>) {
        let mut start = WelcomeStep::Hello;
        if let Some(resume) = resume {
            start = WelcomeStep::from_key(&resume.step).unwrap_or(WelcomeStep::Hello);
            *self.carried.borrow_mut() = resume.essentials;
            tracing::info!(step = ?start, "welcome resumed");
        }
        self.flow.set(WelcomeFlow::at(start));
        self.set_step(start);
        // Read the permissions now, so their step is ready. Reading shows no prompt.
        self.permissions.refresh();
        if !self.host.show(&self.stage, CoverMode::Window) {
            tracing::warn!("no window to show the welcome in");
        }
        self.layout();
    }

    /// Leaves the window without adding anything. The next launch does not reopen it.
    pub(super) fn close(&self) {
        if !self.done.replace(true) {
            self.cx.prefs.update(|s| s.welcome.resume = None);
            self.host.close(&self.stage);
        }
    }

    /// The Essentials to add at the end: those carried over a restart, or those
    /// picked in this run. Showing the Essentials step drops the carried ones.
    fn picked(&self) -> Vec<(String, String)> {
        let mut picked = self.carried.borrow().clone();
        picked.extend(self.essentials.chosen());
        picked
    }

    /// Saves where the welcome is, so a restart picks it up here. Allowing screen
    /// recording makes macOS quit tandem halfway through.
    fn remember(&self, step: WelcomeStep) {
        let resume = WelcomeResume {
            step: step.key().to_owned(),
            essentials: self.picked(),
        };
        self.cx.prefs.update(|s| s.welcome.resume = Some(resume));
    }

    fn body(&self, step: WelcomeStep) -> Option<&NSView> {
        match step {
            WelcomeStep::Hello => Some(self.privacy.view()),
            WelcomeStep::Import => Some(self.import.view()),
            WelcomeStep::Essentials => Some(self.essentials.view()),
            WelcomeStep::Search => Some(self.search.view()),
            WelcomeStep::Permissions => Some(self.permissions.view()),
            WelcomeStep::DefaultBrowser => Some(self.default_browser.view()),
            WelcomeStep::Agents => Some(self.agents.view()),
        }
    }

    /// Shows a step's words and body, with no motion.
    fn set_step(&self, step: WelcomeStep) {
        match step {
            WelcomeStep::Import => self.import.refresh(),
            WelcomeStep::Essentials => {
                self.carried.borrow_mut().clear();
                self.essentials.load(self.host.essential_urls());
            }
            WelcomeStep::Search => self.search.refresh(),
            WelcomeStep::Permissions => self.permissions.refresh(),
            WelcomeStep::DefaultBrowser => self.default_browser.refresh(),
            WelcomeStep::Agents => self.agents.refresh(),
            WelcomeStep::Hello => self.privacy.refresh(),
        }
        self.remember(step);
        set_text(&self.progress, &step.progress());
        set_text(&self.title, step.title());
        set_text(&self.subtitle, step.subtitle());
        set_text(&self.next.name, step.next_label());
        self.back.tile.setHidden(step.back().is_none());
        for other in WelcomeStep::ALL {
            if let Some(view) = self.body(other) {
                view.setHidden(other != step);
            }
        }
        self.layout();
    }

    /// Moves to a step. The new step fades in and slides the way the human went,
    /// starting in this frame. The bar runs to its new length.
    fn play(&self, transition: Transition) {
        let motion = transition.motion(reduce_motion());
        let from_bar = self.bar.frame();
        self.set_step(transition.to);
        let to_bar = self.bar.frame();
        self.bar.setFrame(from_bar);
        animate_eased(motion.progress, Ease::Out, || self.bar.setFrame(to_bar));

        let rest = self.content.frame();
        let mut start = rest;
        start.origin.x += motion.shift;
        self.content.setFrame(start);
        self.content.setAlphaValue(0.0);
        animate(motion.duration, || {
            self.content.setFrame(rest);
            self.content.setAlphaValue(1.0);
        });
        tracing::debug!(step = ?transition.to, "welcome step");
    }

    fn go_back(&self) {
        let mut flow = self.flow.get();
        let moved = flow.back();
        self.flow.set(flow);
        if let Some(transition) = moved {
            self.play(transition);
        }
    }

    fn go_next(&self) {
        let mut flow = self.flow.get();
        let moved = flow.forward();
        self.flow.set(flow);
        match moved {
            Some(transition) => self.play(transition),
            None => self.finish(),
        }
    }

    /// Adds the chosen Essentials and leaves.
    fn finish(&self) {
        if self.done.get() {
            return;
        }
        let chosen = self.picked();
        if !chosen.is_empty() {
            let added = self.host.add_essential_pages(&chosen);
            tracing::info!(added, "welcome added essentials");
        }
        self.close();
    }

    fn skip(&self) {
        tracing::info!(step = ?self.flow.get().step(), "welcome skipped");
        self.close();
    }

    fn layout(&self) {
        let size = self.stage.bounds().size;
        let step = self.flow.get().step();
        let width = WelcomeLayout::new(size.width, size.height, WelcomeHeights::default())
            .column
            .width;
        let heights = WelcomeHeights {
            title: measure(&self.title, width),
            subtitle: measure(&self.subtitle, width),
            body: self.body(step).map_or(0.0, |b| b.frame().size.height),
            control: crate::model::welcome::BUTTON_HEIGHT,
        };
        let l = WelcomeLayout::new(size.width, size.height, heights);

        // The progress row: where you are on the left, Skip on the right.
        let row = l.top_row;
        let caption = text::CAPTION.line;
        self.progress.setHidden(step.progress().is_empty());
        self.progress.setFrame(ns_rect(Rect::new(
            row.x,
            row.y + ((row.height - caption) / 2.0).round(),
            row.width / 2.0,
            caption,
        )));
        let skip = self.skip.width();
        // Quiet buttons line their words up with the column's edge.
        self.skip
            .place(row.x + row.width - skip + space::S24, row.y, skip);
        self.track.setFrame(ns_rect(l.track));
        self.bar.setFrame(ns_rect(l.bar(step.fraction())));

        // The step itself, in a view the size of the stage, so it can slide.
        self.content
            .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
        self.title.setFrame(ns_rect(l.title));
        self.subtitle.setFrame(ns_rect(l.subtitle));
        if let Some(body) = self.body(step) {
            let own = body.frame().size;
            body.setFrame(NSRect::new(
                NSPoint::new(l.body.x, l.body.y),
                NSSize::new(own.width, own.height),
            ));
        }
        // The picker's tiles change as suggestions load, so their clicks are
        // registered again on every layout.
        self.stage.drop_targets(TILE);
        for (i, tile) in self.essentials.tile_views().iter().enumerate() {
            self.stage.target(TILE + i, tile);
        }
        let footer = l.footer;
        let next = self.next.width();
        self.next
            .place(footer.x + footer.width - next, footer.y, next);
        self.back
            .place(footer.x - space::S24, footer.y, self.back.width());
    }
}
