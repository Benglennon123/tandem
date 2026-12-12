//! The page's views: the list on the left, the head of the agent showing, and its
//! rows in a column that scrolls. Rebuilt from the model on each render.
//!
//! The head is the agent's mark and name, its status in mono, then its figures
//! with Pause and Stop at their right, over a hairline.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSSize};

use super::super::pill::mark::MarkView;
use super::super::rows::STATUS_DOT;
use super::body::{Column, fill_body, rect};
use super::chip::{Chip, ChipLook};
use super::connect::Connect;
use super::list::fill_list;
use super::rules::Rules;
use super::{AgentsAction, AgentsView};
use crate::mac::controller::cover::AGENTS_TITLE;
use crate::mac::settings::{ButtonLook, ButtonViews, Flipped, Stage, StageEvent, StageKey};
use crate::mac::style::{breathe, color, label, set_text, text_width};
use crate::mac::views::{Fill, Surface};
use crate::mac::{CoverHost, CoverMode};
use crate::model::agent_center::{AgentHeader, Dot, HaltButton, Pick, body_rows, list_rows};
use crate::model::agent_mark::mark_for;
use crate::model::settings_page::NAV;
use crate::tokens::agents_page::{BODY_MAX, BUTTON, MARK};
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, space, text};

/// Target ids of the fixed buttons. Rows count from [`FIRST_ROW`].
const DONE: usize = 1;
const HALT: usize = 2;
const STOP: usize = 3;
const CONFIRM: usize = 4;
const CANCEL: usize = 5;
pub(super) const FIRST_ROW: usize = 100;

/// Between the list and the agent column.
const GAP: f64 = space::S48;

/// The page, while it covers a window.
pub(super) struct Page {
    host: CoverHost,
    on_action: Rc<dyn Fn(AgentsAction)>,
    pub(super) stage: Retained<Stage>,
    heading: Retained<NSTextField>,
    list_scroll: Retained<NSScrollView>,
    list: Retained<Flipped>,
    mark: MarkView,
    name: Retained<NSTextField>,
    status: Retained<NSTextField>,
    dot: Retained<Surface>,
    facts: Retained<Flipped>,
    rule: Retained<Surface>,
    halt: Chip,
    stop: Chip,
    ask: Retained<NSTextField>,
    confirm: Chip,
    cancel: Chip,
    done: ButtonViews,
    scroll: Retained<NSScrollView>,
    document: Retained<Flipped>,
    empty: Retained<NSTextField>,
    empty_line: Retained<NSTextField>,
    /// The site rules, in place of an agent's column while picked.
    rules: Rc<Rules>,
    /// The site rules show.
    on_rules: Cell<bool>,
    /// Connecting agent apps, in place of an agent's column while picked.
    connect: Rc<Connect>,
    /// Connect an agent shows.
    on_connect: Cell<bool>,
    /// What each row target does, from [`FIRST_ROW`].
    pub(super) presses: RefCell<Vec<AgentsAction>>,
    header: RefCell<Option<AgentHeader>>,
    confirming: Cell<bool>,
    closed: Cell<bool>,
}

impl Page {
    pub(super) fn new(
        mtm: MainThreadMarker,
        host: CoverHost,
        profile: &Path,
        on_action: Rc<dyn Fn(AgentsAction)>,
    ) -> Rc<Self> {
        let stage = Stage::new(mtm, Fill::Page);
        let rules = Rules::new(mtm, profile, &stage);
        stage.scroll_with(rules.scroll());
        let connect = Connect::new(mtm, &stage);
        stage.scroll_with(connect.scroll());
        let ui = |s: &str, style, tint| label(mtm, s, style, Face::Ui, tint);
        let chip = |words: &str, look| Chip::new(mtm, &stage, words, look, false);
        let this = Rc::new(Self {
            heading: ui("Agents", text::HEADING, Color::Ink),
            list_scroll: scroll_view(mtm),
            list: Flipped::new(mtm),
            mark: MarkView::new(mtm, &stage, false),
            // The agent's name, as the agent panel shows it.
            name: label(mtm, "", text::NAME, Face::Display, Color::Ink),
            status: label(mtm, "", text::SMALL, Face::Mono, Color::Ink3),
            dot: Surface::decoration(mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0),
            facts: Flipped::new(mtm),
            rule: Surface::decoration(mtm, Fill::Separator, 0.0),
            halt: chip("Pause", ChipLook::Outline),
            stop: chip("Stop", ChipLook::Danger),
            ask: ui("", text::SMALL, Color::Ink2),
            cancel: chip("Cancel", ChipLook::Outline),
            // Stop ends the agent's session, so it reads as `danger`. Never the accent.
            confirm: chip("Stop", ChipLook::StrongDanger),
            done: stage.button(mtm, DONE, ButtonLook::Quiet, &stage),
            scroll: scroll_view(mtm),
            document: Flipped::new(mtm),
            empty: label(
                mtm,
                "No agents yet",
                text::DISPLAY,
                Face::Display,
                Color::Ink,
            ),
            empty_line: ui(
                "When an agent connects to tandem, you see here what it does. \
                 Connect an agent to start.",
                text::BODY,
                Color::Ink2,
            ),
            rules,
            on_rules: Cell::new(false),
            connect,
            on_connect: Cell::new(false),
            presses: RefCell::new(Vec::new()),
            header: RefCell::new(None),
            confirming: Cell::new(false),
            closed: Cell::new(false),
            stage,
            host,
            on_action,
        });
        set_text(&this.done.name, "Done");
        for (id, chip) in [
            (HALT, &this.halt),
            (STOP, &this.stop),
            (CONFIRM, &this.confirm),
            (CANCEL, &this.cancel),
        ] {
            this.stage.target(id, &chip.tile);
        }
        for view in [
            &*this.heading as &NSView,
            &*this.name,
            &*this.status,
            &*this.dot,
            &*this.facts,
            &*this.rule,
            &*this.ask,
            &*this.empty,
            &*this.empty_line,
        ] {
            this.stage.addSubview(view);
        }
        this.list_scroll.setDocumentView(Some(&this.list));
        this.scroll.setDocumentView(Some(&this.document));
        this.stage.addSubview(&this.list_scroll);
        this.stage.addSubview(&this.scroll);
        this.stage.scroll_with(&this.list_scroll);
        this.stage.scroll_with(&this.scroll);
        let weak = Rc::downgrade(&this);
        this.stage.on_event(move |event| {
            if let Some(this) = weak.upgrade() {
                this.event(event);
            }
        });
        this
    }

    pub(super) fn show(&self, view: &AgentsView<'_>) {
        if !self
            .host
            .show_titled(&self.stage, CoverMode::Page, AGENTS_TITLE)
        {
            tracing::warn!("no window to show the agents page in");
        }
        self.render(view);
    }

    pub(super) fn showing(&self) -> bool {
        !self.closed.get() && self.host.showing(&self.stage)
    }

    pub(super) fn close(&self) {
        if !self.closed.replace(true) {
            self.host.close(&self.stage);
            tracing::info!("agents page closed");
        }
    }

    fn event(&self, event: StageEvent) {
        let header = self.header.borrow().clone();
        let agent = header.as_ref().and_then(|h| h.agent);
        let action = match event {
            StageEvent::Resized => return self.layout(),
            StageEvent::Pressed(DONE) | StageEvent::Key(StageKey::Escape) => return self.close(),
            StageEvent::Pressed(HALT) => match header.as_ref().and_then(|h| h.halt) {
                Some(HaltButton::Pause) => agent.map(AgentsAction::Pause),
                Some(HaltButton::Resume) => agent.map(AgentsAction::Resume),
                None => None,
            },
            StageEvent::Pressed(STOP) => return self.ask_to_stop(true),
            StageEvent::Pressed(CANCEL) => return self.ask_to_stop(false),
            StageEvent::Pressed(CONFIRM) => {
                self.ask_to_stop(false);
                agent.map(AgentsAction::Stop)
            }
            StageEvent::Pressed(id) if id >= FIRST_ROW => {
                self.presses.borrow().get(id - FIRST_ROW).cloned()
            }
            StageEvent::Pressed(_) | StageEvent::Key(_) => None,
        };
        if let Some(action) = action {
            tracing::info!(?action, "agents page");
            if matches!(action, AgentsAction::GoTo(_)) {
                self.close();
            }
            (self.on_action)(action);
        }
    }

    /// Shows or hides the question a stop asks first.
    fn ask_to_stop(&self, ask: bool) {
        self.confirming.set(ask);
        if let Some(head) = self.header.borrow().as_ref() {
            set_text(
                &self.ask,
                &format!("Stop {}? Its tabs stay open.", head.title),
            );
        }
        self.layout();
    }

    /// Builds the list and the column from the model, then lays them out.
    pub(super) fn render(&self, view: &AgentsView<'_>) {
        self.stage.drop_targets(FIRST_ROW);
        self.presses.borrow_mut().clear();
        let rows = list_rows(view.center);
        let on_rules = view.center.pick() == Some(&Pick::Rules);
        // Read the rules again each time they are picked, not on every redraw.
        if on_rules && !self.on_rules.get() {
            self.rules.refresh();
        }
        self.on_rules.set(on_rules);
        let on_connect = view.center.pick() == Some(&Pick::Connect);
        // Look for apps again each time the pane is picked, not on every redraw.
        if on_connect && !self.on_connect.get() {
            self.connect.refresh();
        }
        self.on_connect.set(on_connect);
        let (_, width) = self.columns();
        let body = body_rows(view.center, view.rules, SystemTime::now());
        let list_height = fill_list(&Column::new(self, &self.list, NAV), &rows);
        self.list.setFrameSize(NSSize::new(NAV, list_height));
        let body_height = match &body {
            Some((_, rows)) => fill_body(&Column::new(self, &self.document, width), rows, view),
            None => 0.0,
        };
        self.document
            .setFrameSize(NSSize::new(width, body_height + space::S48));
        let header = body.map(|(header, _)| header);
        if header.as_ref().and_then(|h| h.agent)
            != self.header.borrow().as_ref().and_then(|h| h.agent)
        {
            self.confirming.set(false);
        }
        if let Some(head) = &header {
            self.show_head(head);
        }
        let empty = !on_rules
            && !on_connect
            && view.center.agents().is_empty()
            && view.center.earlier().is_empty();
        self.empty.setHidden(!empty);
        self.empty_line.setHidden(!empty);
        *self.header.borrow_mut() = header;
        self.layout();
    }

    /// Sets the head's words, dot and figures.
    fn show_head(&self, head: &AgentHeader) {
        set_text(&self.name, &head.title);
        set_text(&self.status, &head.status);
        let tint = match head.dot {
            Dot::Working => Color::Accent,
            Dot::NeedsYou => Color::NeedsYou,
            Dot::Paused | Dot::None => Color::Ink3,
        };
        self.status.setTextColor(Some(&color(tint)));
        self.dot.set_fill(Fill::Status(tint));
        breathe(&self.dot, head.dot == Dot::Working);
        let resume = head.halt == Some(HaltButton::Resume);
        self.halt.set_words(if resume { "Resume" } else { "Pause" });
        // Resume is what the human came back to press, so it is the strong one.
        self.halt.set_look(if resume {
            ChipLook::Strong
        } else {
            ChipLook::Outline
        });
        self.fill_facts(head);
    }

    /// Lays the figures out side by side: each number over what it counts.
    fn fill_facts(&self, head: &AgentHeader) {
        for old in self.facts.subviews().iter() {
            old.removeFromSuperview();
        }
        let mtm = self.stage.mtm();
        let value = TypeStyle {
            weight: Weight::Medium,
            ..text::TITLE
        };
        let mut x = 0.0;
        for fact in &head.facts {
            let v = label(mtm, &fact.value, value, Face::Ui, Color::Ink);
            let l = label(mtm, fact.label, text::CAPTION, Face::Ui, Color::Ink3);
            let w = text_width(&v).max(text_width(&l));
            v.setFrame(rect(x, 0.0, w, value.line));
            l.setFrame(rect(x, value.line, w, text::CAPTION.line));
            self.facts.addSubview(&v);
            self.facts.addSubview(&l);
            x += w + space::S32;
        }
        self.facts
            .setFrameSize(NSSize::new(x, value.line + text::CAPTION.line));
    }

    fn margin(&self) -> f64 {
        if self.stage.bounds().size.width < 720.0 {
            space::S24
        } else {
            space::S48
        }
    }

    /// The list's x and the agent column's width. The two sit centred on the
    /// sheet, no nearer its left edge than the margin.
    fn columns(&self) -> (f64, f64) {
        let width = self.stage.bounds().size.width;
        let m = self.margin();
        let body = (width - 2.0 * m - NAV - GAP).clamp(240.0, BODY_MAX);
        let left = ((width - NAV - GAP - body) / 2.0).max(m).round();
        (left, body)
    }

    fn layout(&self) {
        let size = self.stage.bounds().size;
        let m = self.margin();
        let (left, w) = self.columns();
        let x = left + NAV + GAP;
        let top = space::S48;
        let line = text::HEADING.line;
        self.heading.setFrame(rect(
            left + space::S12,
            top + (MARK - line) / 2.0,
            NAV,
            line,
        ));
        let list_top = top + MARK + space::S24;
        self.list_scroll.setFrame(rect(
            left,
            list_top,
            NAV + space::S16,
            (size.height - list_top).max(0.0),
        ));
        let done_w = self.done.width();
        self.done
            .place(size.width - m - done_w + space::S24, space::S16, done_w);

        let head = self.header.borrow().clone();
        let shown = head.is_some();
        for v in [
            &*self.name as &NSView,
            &*self.status,
            &*self.facts,
            &*self.rule,
            &*self.scroll,
        ] {
            v.setHidden(!shown);
        }
        let pane = |on: bool| {
            (on && !shown).then(|| rect(x, top, w + space::S16, (size.height - top).max(0.0)))
        };
        self.rules.place(pane(self.on_rules.get()), w);
        self.connect.place(pane(self.on_connect.get()), w);
        let Some(head) = head else {
            self.mark.hide();
            for chip in [&self.halt, &self.stop, &self.confirm, &self.cancel] {
                chip.set_hidden(true);
            }
            self.ask.setHidden(true);
            self.dot.setHidden(true);
            return self.place_empty(x, w, size.height);
        };
        self.mark
            .show(self.stage.mtm(), mark_for(&head.name), x, top, MARK);
        let nx = x + MARK + space::S16;
        let name_top = top + ((MARK - text::NAME.line - text::SMALL.line) / 2.0).round();
        self.name
            .setFrame(rect(nx, name_top, x + w - nx, text::NAME.line));
        let sy = name_top + text::NAME.line;
        self.dot.setHidden(head.dot == Dot::None);
        self.dot.setFrame(rect(
            nx,
            (sy + (text::SMALL.line - STATUS_DOT) / 2.0).round(),
            STATUS_DOT,
            STATUS_DOT,
        ));
        let sx = if head.dot == Dot::None {
            nx
        } else {
            nx + STATUS_DOT + space::S8
        };
        self.status
            .setFrame(rect(sx, sy, x + w - sx, text::SMALL.line));

        // The figures, with the buttons at their right.
        let fy = top + MARK + space::S24;
        let fh = self.facts.frame().size.height;
        self.facts.setFrameOrigin(NSPoint::new(x, fy));
        self.place_buttons(&head, x + w, (fy + (fh - BUTTON) / 2.0).round());

        let ry = fy + fh + space::S24;
        self.rule.setFrame(rect(x, ry, w, HAIRLINE));
        let scroll_top = ry + space::S24;
        self.scroll.setFrame(rect(
            x,
            scroll_top,
            w + space::S16,
            (size.height - scroll_top).max(0.0),
        ));
    }

    /// Pause or Resume and Stop, right to left from `right`, or the question a
    /// stop asks first.
    fn place_buttons(&self, head: &AgentHeader, right: f64, y: f64) {
        let asking = self.confirming.get() && head.stop;
        let mut r = right;
        let mut put = |chip: &Chip, on: bool| {
            chip.set_hidden(!on);
            if on {
                r -= chip.width();
                chip.place(r, y, BUTTON);
                r -= space::S8;
            }
        };
        put(&self.confirm, asking);
        put(&self.cancel, asking);
        put(&self.stop, head.stop && !asking);
        put(&self.halt, head.halt.is_some() && !asking);
        self.ask.setHidden(!asking);
        if asking {
            let aw = text_width(&self.ask);
            self.ask.setFrame(rect(
                r - aw - space::S4,
                y + (BUTTON - text::SMALL.line) / 2.0,
                aw,
                text::SMALL.line,
            ));
        }
    }

    fn place_empty(&self, x: f64, w: f64, height: f64) {
        let y = (height / 3.0).round();
        self.empty.setFrame(rect(x, y, w, text::DISPLAY.line));
        self.empty_line.setFrame(rect(
            x,
            y + text::DISPLAY.line + space::S8,
            w,
            text::BODY.line,
        ));
    }
}

/// A clear scroll view whose scroller shows only while scrolling.
pub(super) fn scroll_view(mtm: MainThreadMarker) -> Retained<NSScrollView> {
    let scroll =
        NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, 0.0, 400.0, 400.0));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll
}
