//! The first-run welcome: import, Essentials, agents and the default browser, on
//! the page sheet with the sidebar beside it.
//!
//! The steps, their words, the layout and the motion are `model::welcome`. What the
//! human picks lands in the sidebar at once: an import's folders and favorites, and
//! each Essential as it is picked. So there is nothing to add at the end, and
//! leaving early keeps what was done. `mac::controller::cover` hosts the view, and
//! says when it is gone, since opening any tab leaves the welcome.
//!
//! Import is the settings section in fewer words, the agents step shows what the
//! agents page does, and `reports` is the switches on the first step. They share the
//! settings page's [`Prefs`], so a choice made here shows in Settings too.
//!
//! [`Prefs`]: super::Prefs

mod agents;
mod essentials;
mod reports;

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_settings::WelcomeResume;
use tandem_telemetry::Event;

use super::default_browser::{is_default_browser, make_default};
use super::stage::{ButtonLook, ButtonViews, Stage, StageEvent, StageKey};
use super::{Cx, Flipped, Section};
use crate::mac::style::{animate, color, font, ns_rect, reduce_motion, set_text, text_width};
use crate::mac::views::Fill;
use crate::mac::{CoverHost, CoverPage};
use crate::model::layout::Rect;
use crate::model::welcome::{
    BACK_LABEL, BUTTON_HEIGHT, COLUMN, Direction, SKIP_LABEL, StepEnd, StepState, WelcomeFlow,
    WelcomeHeights, WelcomeLayout, WelcomeStep,
};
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
    /// Set once the welcome is over, however it ended.
    done: Cell<bool>,
    /// The human moved on while suggestions were still loading.
    waiting: Cell<bool>,
    /// macOS is asking whether tandem may be the default browser.
    asking: Cell<bool>,
    progress: Retained<NSTextField>,
    title: Retained<NSTextField>,
    subtitle: Retained<NSTextField>,
    import: Rc<super::import::ImportSection>,
    reports: Rc<reports::Reports>,
    essentials: Rc<essentials::EssentialsPicker>,
    agents: Rc<agents::AgentsSection>,
    /// Goes back a step, or skips setup on the first.
    back: ButtonViews,
    /// Moves on without doing the step.
    quiet: ButtonViews,
    /// Does the step, or carries on once it is done. Return does the same.
    strong: ButtonViews,
}

/// The ids the stage reports the buttons as.
const STRONG: usize = 0;
const BACK: usize = 1;
const QUIET: usize = 2;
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

/// The height `field` needs when wrapped to the column.
fn measure(field: &NSTextField) -> f64 {
    field.setPreferredMaxLayoutWidth(COLUMN);
    field.intrinsicContentSize().height.ceil()
}

impl Welcome {
    pub(super) fn new(cx: Rc<Cx>, host: CoverHost) -> Rc<Self> {
        let mtm = cx.mtm;
        let stage = Stage::new(mtm, Fill::Page);
        let content = Flipped::new(mtm);
        let subtitle_style = TypeStyle {
            weight: Weight::Regular,
            ..text::TITLE
        };
        let this = Rc::new(Self {
            progress: cx.label("", text::CAPTION, Color::Ink2),
            back: stage.button(mtm, BACK, ButtonLook::Quiet, &content),
            quiet: stage.button(mtm, QUIET, ButtonLook::Quiet, &content),
            strong: stage.button(mtm, STRONG, ButtonLook::Filled, &content),
            title: paragraph(mtm, text::HERO, Face::Display, Color::Ink),
            subtitle: paragraph(mtm, subtitle_style, Face::Ui, Color::Ink2),
            import: super::import::ImportSection::brief(&cx),
            reports: reports::Reports::new(&cx),
            essentials: essentials::EssentialsPicker::new(&cx, host.clone()),
            agents: agents::AgentsSection::new(&cx),
            flow: Cell::new(WelcomeFlow::at(WelcomeStep::Import)),
            done: Cell::new(false),
            waiting: Cell::new(false),
            asking: Cell::new(false),
            content,
            stage,
            host,
            cx: Rc::clone(&cx),
        });
        for view in [
            &*this.title as &NSView,
            &*this.subtitle,
            &*this.progress,
            this.import.view(),
            this.reports.view(),
            this.essentials.view(),
            this.agents.view(),
        ] {
            this.content.addSubview(view);
        }
        this.stage.addSubview(&this.content);
        this.wire();
        this
    }

    /// Connects the sections, the buttons and the keys.
    fn wire(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.cx.set_relayout(move || {
            if let Some(this) = weak.upgrade() {
                this.layout();
            }
        });
        // Suggestions and their icons start loading as soon as an import lands,
        // so the Essentials step is ready when the human gets there.
        let weak = Rc::downgrade(self);
        self.cx.set_imported(move || {
            if let Some(this) = weak.upgrade() {
                this.essentials.load();
            }
        });
        let weak = Rc::downgrade(self);
        self.essentials.on_loaded(move || {
            if let Some(this) = weak.upgrade()
                && this.waiting.take()
            {
                this.go_next(this.import_end());
            }
        });
        let weak = Rc::downgrade(self);
        self.stage.on_event(move |event| {
            let Some(this) = weak.upgrade() else { return };
            match event {
                StageEvent::Resized => this.layout(),
                StageEvent::Pressed(STRONG) | StageEvent::Key(StageKey::Return) => {
                    this.press_strong();
                }
                StageEvent::Pressed(QUIET) => this.press_quiet(),
                StageEvent::Pressed(BACK) if this.flow.get().is_first() => this.leave(),
                StageEvent::Pressed(BACK) => this.go_back(),
                StageEvent::Key(StageKey::Escape) => this.leave(),
                StageEvent::Pressed(id) if id >= TILE => this.essentials.toggle(id - TILE),
                StageEvent::Pressed(_) | StageEvent::Key(_) => {}
            }
        });
    }

    /// Shows on the page sheet, on the first step or where `resume` left off.
    pub(super) fn show(self: &Rc<Self>, resume: Option<WelcomeResume>) {
        let start = resume
            .and_then(|r| WelcomeStep::from_key(&r.step))
            .unwrap_or(WelcomeStep::Import);
        self.flow.set(WelcomeFlow::at(start));
        self.essentials.load();
        self.set_step(start);
        let weak: Weak<Self> = Rc::downgrade(self);
        // The human opened a tab, went to another space or closed the page.
        let gone = move || {
            if let Some(this) = weak.upgrade() {
                this.leave();
            }
        };
        if !self.host.show_until(&self.stage, CoverPage::Welcome, gone) {
            tracing::warn!("no window to show the welcome in");
        }
        tracing::info!(step = ?start, "welcome shown");
        self.layout();
    }

    /// Ends the welcome before its last step. The next launch does not reopen it.
    pub(super) fn leave(&self) {
        if !self.done.get() {
            self.record(StepEnd::Left);
            self.close();
        }
    }

    fn close(&self) {
        if !self.done.replace(true) {
            self.cx.prefs.update(|s| s.welcome.resume = None);
            self.host.close(&self.stage);
        }
    }

    fn record(&self, end: StepEnd) {
        let step = self.flow.get().step();
        tracing::info!(?step, ?end, "welcome step ended");
        tandem_telemetry::record(Event::WelcomeStep {
            step: step.key(),
            ended: end.name(),
        });
    }

    /// Where the step showing stands.
    fn state(&self) -> StepState {
        let done = match self.flow.get().step() {
            WelcomeStep::Import if self.import.running() || self.waiting.get() => {
                return StepState::Busy;
            }
            WelcomeStep::DefaultBrowser if self.asking.get() => return StepState::Busy,
            WelcomeStep::Import => self.import.nothing_left(),
            WelcomeStep::Essentials => true,
            WelcomeStep::Agents => self.agents.connected(),
            WelcomeStep::DefaultBrowser => is_default_browser() == Some(true),
        };
        if done {
            StepState::Done
        } else {
            StepState::Open
        }
    }

    /// How the import step ends when the human moves on: a Mac with no other
    /// browser has nothing to do there.
    fn import_end(&self) -> StepEnd {
        if self.import.imported_any() {
            StepEnd::Done
        } else {
            StepEnd::Passed
        }
    }

    /// The strong button, or Return. Does nothing while the step has none.
    fn press_strong(self: &Rc<Self>) {
        let step = self.flow.get().step();
        let state = self.state();
        if step.buttons(state).strong.is_none() {
            return;
        }
        match step {
            WelcomeStep::DefaultBrowser if state == StepState::Open => self.ask_default(),
            WelcomeStep::Import => self.go_next(self.import_end()),
            _ => self.go_next(StepEnd::Done),
        }
    }

    fn press_quiet(self: &Rc<Self>) {
        self.go_next(StepEnd::Passed);
    }

    /// Asks macOS to make tandem the default browser. A yes ends the welcome.
    fn ask_default(self: &Rc<Self>) {
        self.asking.set(true);
        self.layout();
        let weak = Rc::downgrade(self);
        make_default(Rc::new(move || {
            let Some(this) = weak.upgrade() else { return };
            this.asking.set(false);
            if is_default_browser() == Some(true) && !this.done.get() {
                this.go_next(StepEnd::Done);
            } else {
                this.layout();
            }
        }));
    }

    fn go_next(&self, end: StepEnd) {
        let mut flow = self.flow.get();
        if flow.step() == WelcomeStep::Import {
            if self.essentials.loading() {
                self.waiting.set(true);
                self.layout();
                return;
            }
            flow.set_essentials(self.essentials.any());
        }
        if flow.step() != WelcomeStep::DefaultBrowser {
            flow.set_default_browser(is_default_browser() != Some(true));
        }
        self.record(end);
        match flow.forward() {
            Some(step) => {
                self.flow.set(flow);
                self.play(step, Direction::Forward);
            }
            None => self.close(),
        }
    }

    fn go_back(&self) {
        let mut flow = self.flow.get();
        if let Some(step) = flow.back() {
            self.flow.set(flow);
            self.play(step, Direction::Back);
        }
    }

    /// The step's body. The default browser step is only words.
    fn body(&self, step: WelcomeStep) -> Option<&NSView> {
        match step {
            WelcomeStep::Import => Some(self.import.view()),
            WelcomeStep::Essentials => Some(self.essentials.view()),
            WelcomeStep::Agents => Some(self.agents.view()),
            WelcomeStep::DefaultBrowser => None,
        }
    }

    /// Shows a step's words and body, with no motion, and saves where the welcome
    /// is, so a restart picks it up here.
    fn set_step(&self, step: WelcomeStep) {
        match step {
            WelcomeStep::Import => self.import.refresh(),
            WelcomeStep::Agents => self.agents.refresh(),
            WelcomeStep::Essentials | WelcomeStep::DefaultBrowser => {}
        }
        self.essentials.set_showing(step == WelcomeStep::Essentials);
        self.cx.prefs.update(|s| {
            s.welcome.resume = Some(WelcomeResume {
                step: step.key().to_owned(),
            });
        });
        set_text(&self.title, step.title());
        set_text(&self.subtitle, step.subtitle());
        for other in WelcomeStep::ALL {
            if let Some(view) = self.body(other) {
                view.setHidden(other != step);
            }
        }
        self.reports.view().setHidden(step != WelcomeStep::Import);
        self.layout();
    }

    /// Moves to a step. The new step fades in and slides the way the human went,
    /// starting in this frame.
    fn play(&self, step: WelcomeStep, direction: Direction) {
        let motion = direction.motion(reduce_motion());
        self.set_step(step);
        let rest = self.content.frame();
        let mut start = rest;
        start.origin.x += motion.shift;
        self.content.setFrame(start);
        self.content.setAlphaValue(0.0);
        animate(motion.duration, || {
            self.content.setFrame(rest);
            self.content.setAlphaValue(1.0);
        });
    }

    fn layout(&self) {
        let size = self.stage.bounds().size;
        let step = self.flow.get().step();
        let own = self.body(step).map_or(0.0, |b| b.frame().size.height);
        let reports = self.reports.view();
        // The switches sit under the import list, apart from it.
        let extra = if reports.isHidden() {
            0.0
        } else {
            space::S24 + reports.frame().size.height
        };
        let l = WelcomeLayout::new(
            size.width,
            size.height,
            WelcomeHeights {
                title: measure(&self.title),
                subtitle: measure(&self.subtitle),
                body: own + extra,
            },
        );
        // A view the size of the stage, so it can slide.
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
        reports.setFrameOrigin(NSPoint::new(l.body.x, l.body.y + own + space::S24));
        // The picker's tiles change as suggestions load, so their clicks are
        // registered again on every layout.
        self.stage.drop_targets(TILE);
        for (i, tile) in self.essentials.tile_views().iter().enumerate() {
            self.stage.target(TILE + i, tile);
        }
        self.place_footer(l.footer);
    }

    /// "2 of 4" and the way back on the left, and the ways on at the right.
    fn place_footer(&self, footer: Rect) {
        let flow = self.flow.get();
        set_text(&self.progress, &flow.progress());
        let line = text::CAPTION.line;
        let count = text_width(&self.progress).ceil();
        self.progress.setFrame(ns_rect(Rect::new(
            footer.x,
            footer.y + ((BUTTON_HEIGHT - line) / 2.0).round(),
            count,
            line,
        )));
        let words = if flow.is_first() {
            SKIP_LABEL
        } else {
            BACK_LABEL
        };
        set_text(&self.back.name, words);
        self.back
            .place(footer.x + count, footer.y, self.back.width());

        let buttons = flow.step().buttons(self.state());
        let mut right = footer.max_x();
        for (views, words) in [(&self.strong, buttons.strong), (&self.quiet, buttons.quiet)] {
            views.tile.setHidden(words.is_none());
            let Some(words) = words else { continue };
            set_text(&views.name, words);
            let width = views.width();
            // Quiet words at the edge line up with the column, not their tile.
            let edge = buttons.strong.is_none() && std::ptr::eq(views, &raw const self.quiet);
            let x = right - width + if edge { space::S24 } else { 0.0 };
            views.place(x, footer.y, width);
            right -= width;
        }
    }
}
