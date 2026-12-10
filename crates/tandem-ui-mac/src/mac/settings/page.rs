//! The settings page, on the page sheet beside the sidebar.
//!
//! The panes, their words and the layout are `model::settings_page`. A list of
//! panes runs down the left. The pane you picked shows on the right, under its
//! title, in a column that scrolls when the window is short. Done or Escape
//! leaves, and the arrow keys walk the list. `mac::controller::cover` hosts the
//! view in the window.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::stage::{ButtonLook, ButtonViews, Stage, StageEvent, StageKey};
use super::{BODY_WIDTH, Cx, Flipped, Section};
use crate::mac::style::{animate, color, label, ns_rect, place_label, set_text};
use crate::mac::views::{Fill, Surface};
use crate::mac::{CoverHost, CoverMode};
use crate::model::layout::Rect;
use crate::model::settings_page::{ROW_HEIGHT, SettingsHeights, SettingsLayout, SettingsPane};
use crate::tokens::{Color, Face, motion, radius, space, text};

/// The target id of Done. Rows use their pane's index.
const DONE: usize = 100;

/// One row in the list of panes.
struct NavRow {
    pane: SettingsPane,
    tile: Retained<Surface>,
    name: Retained<NSTextField>,
}

/// The settings page, while it covers a browser window.
pub(super) struct SettingsPage {
    /// Holds the targets of the sections' controls, which hold them only weakly.
    _cx: Rc<Cx>,
    host: CoverHost,
    stage: Retained<Stage>,
    heading: Retained<NSTextField>,
    rows: Vec<NavRow>,
    title: Retained<NSTextField>,
    subtitle: Retained<NSTextField>,
    scroll: Retained<NSScrollView>,
    /// Holds every pane's body. Only the one showing is visible.
    document: Retained<Flipped>,
    sections: Vec<(SettingsPane, Rc<dyn Section>)>,
    done: ButtonViews,
    pane: Cell<SettingsPane>,
    /// Set once the page has left the window.
    closed: Cell<bool>,
}

impl SettingsPage {
    pub(super) fn new(cx: Rc<Cx>, host: CoverHost) -> Rc<Self> {
        let mtm = cx.mtm;
        let stage = Stage::new(mtm, Fill::Page);
        let sections: Vec<(SettingsPane, Rc<dyn Section>)> = SettingsPane::shown()
            .into_iter()
            .map(|pane| (pane, section(&cx, &host, pane)))
            .collect();
        let rows = SettingsPane::shown()
            .into_iter()
            .map(|pane| nav_row(mtm, pane))
            .collect();
        let subtitle = cx.paragraph("", text::BODY, Color::Ink2);
        let this = Rc::new(Self {
            heading: cx.label("Settings", text::HEADING, Color::Ink),
            title: cx.label("", text::HEADING, Color::Ink),
            subtitle,
            scroll: scroll_view(mtm),
            document: Flipped::new(mtm),
            done: stage.button(mtm, DONE, ButtonLook::Quiet, &stage),
            pane: Cell::new(SettingsPane::default()),
            closed: Cell::new(false),
            sections,
            rows,
            stage,
            host,
            _cx: Rc::clone(&cx),
        });
        set_text(&this.done.name, "Done");
        for view in [&*this.heading as &NSView, &*this.title, &*this.subtitle] {
            this.stage.addSubview(view);
        }
        for row in &this.rows {
            this.stage.addSubview(&row.tile);
            this.stage.target(row.pane.index(), &row.tile);
        }
        for (_, section) in &this.sections {
            this.document.addSubview(section.view());
        }
        this.scroll.setDocumentView(Some(&this.document));
        this.stage.addSubview(&this.scroll);

        let weak = Rc::downgrade(&this);
        cx.set_relayout(move || {
            if let Some(this) = weak.upgrade() {
                this.layout();
            }
        });
        let weak = Rc::downgrade(&this);
        cx.set_leave(move || {
            if let Some(this) = weak.upgrade() {
                this.close();
            }
        });
        let weak = Rc::downgrade(&this);
        cx.set_go_to(move |pane| {
            if let Some(this) = weak.upgrade() {
                this.select(pane);
            }
        });
        let weak: Weak<Self> = Rc::downgrade(&this);
        this.stage.on_event(move |event| {
            let Some(this) = weak.upgrade() else { return };
            match event {
                StageEvent::Resized => this.layout(),
                StageEvent::Pressed(DONE) | StageEvent::Key(StageKey::Escape) => this.close(),
                StageEvent::Pressed(index) => {
                    if let Some(pane) = SettingsPane::at(index) {
                        this.select(pane);
                    }
                }
                StageEvent::Key(StageKey::Up) => this.select(this.pane.get().up()),
                StageEvent::Key(StageKey::Down) => this.select(this.pane.get().down()),
                StageEvent::Key(StageKey::Return) => {}
            }
        });
        this
    }

    /// Covers the window, on `pane`.
    pub(super) fn show(&self, pane: SettingsPane) {
        self.set_pane(pane);
        if !self.host.show(&self.stage, CoverMode::Page) {
            tracing::warn!("no window to show settings in");
        }
        self.layout();
    }

    /// Leaves the window.
    pub(super) fn close(&self) {
        if !self.closed.replace(true) {
            self.host.close(&self.stage);
            tracing::info!(pane = ?self.pane.get(), "settings closed");
        }
    }

    /// True while the page covers the window `host` reaches.
    pub(super) fn covers(&self, host: &CoverHost) -> bool {
        self.host.same_window(host) && self.host.showing(&self.stage)
    }

    /// The pane showing.
    pub(super) fn pane(&self) -> SettingsPane {
        self.pane.get()
    }

    /// Shows `pane`, as if picked from the list.
    pub(super) fn go_to(&self, pane: SettingsPane) {
        self.select(pane);
    }

    /// Reads the pane showing again, after something outside it changed.
    pub(super) fn refresh(&self) {
        let pane = self.pane.get();
        for (other, section) in &self.sections {
            if *other == pane {
                section.refresh();
            }
        }
        self.layout();
    }

    /// Shows another pane, fading it in.
    fn select(&self, pane: SettingsPane) {
        if pane == self.pane.get() {
            return;
        }
        self.set_pane(pane);
        for view in [&*self.title as &NSView, &*self.subtitle, &*self.scroll] {
            view.setAlphaValue(0.0);
            animate(motion::FAST, || view.setAlphaValue(1.0));
        }
        tracing::debug!(?pane, "settings pane");
    }

    /// Shows a pane's words and body, with no motion.
    fn set_pane(&self, pane: SettingsPane) {
        self.pane.set(pane);
        for (other, section) in &self.sections {
            if *other == pane {
                section.refresh();
            }
            section.view().setHidden(*other != pane);
        }
        for row in &self.rows {
            let on = row.pane == pane;
            row.tile.set_fill(Fill::Result { selected: on });
            row.name
                .setTextColor(Some(&color(if on { Color::Ink } else { Color::Ink2 })));
        }
        set_text(&self.title, pane.title());
        set_text(&self.subtitle, pane.subtitle());
        self.scroll
            .contentView()
            .scrollToPoint(NSPoint::new(0.0, 0.0));
        self.layout();
    }

    fn body(&self) -> Option<&NSView> {
        let pane = self.pane.get();
        self.sections
            .iter()
            .find(|(p, _)| *p == pane)
            .map(|(_, s)| s.view())
    }

    fn layout(&self) {
        let size = self.stage.bounds().size;
        self.subtitle.setPreferredMaxLayoutWidth(BODY_WIDTH);
        let heights = SettingsHeights {
            title: text::HEADING.line,
            subtitle: self.subtitle.intrinsicContentSize().height.ceil(),
        };
        let l = SettingsLayout::new(size.width, size.height, heights, self.done.width());

        self.heading.setFrame(ns_rect(l.heading));
        for row in &self.rows {
            let r = l.row(row.pane);
            row.tile.setFrame(ns_rect(r));
            place_label(
                &row.name,
                space::S12,
                r.width - 2.0 * space::S12,
                ROW_HEIGHT,
            );
        }
        self.title.setFrame(ns_rect(l.title));
        self.subtitle.setFrame(ns_rect(l.subtitle));
        // Quiet buttons line their words up with the column's edge.
        self.done
            .place(l.done.x + space::S24, l.done.y, l.done.width);

        // Room for the scroller beside the body, so it never covers a control.
        let scroll = Rect {
            width: l.body.width + space::S16,
            ..l.body
        };
        self.scroll.setFrame(ns_rect(scroll));
        let height = self.body().map_or(0.0, |b| b.frame().size.height);
        if let Some(body) = self.body() {
            body.setFrameOrigin(NSPoint::new(0.0, 0.0));
        }
        // A bottom margin, so the last control does not sit on the window edge.
        self.document
            .setFrameSize(NSSize::new(BODY_WIDTH, height + space::S48));
    }
}

/// The section that fills a pane.
fn section(cx: &Rc<Cx>, host: &CoverHost, pane: SettingsPane) -> Rc<dyn Section> {
    match pane {
        SettingsPane::Appearance => super::appearance::AppearanceSection::new(cx),
        SettingsPane::Search => super::search::SearchSection::new(cx),
        SettingsPane::Tabs => super::tabs::TabsSection::new(cx),
        SettingsPane::Tailors => super::tailors::TailorsSection::new(cx),
        SettingsPane::Shortcuts => super::shortcuts::ShortcutsSection::new(cx),
        SettingsPane::DefaultBrowser => super::default_browser::DefaultBrowserSection::new(cx),
        SettingsPane::Import => super::import::ImportSection::new(cx),
        SettingsPane::Passwords => super::passwords::PasswordsSection::new(cx, host),
        SettingsPane::Updates => super::updates::UpdatesSection::new(cx),
        SettingsPane::Privacy => super::privacy::PrivacySection::new(cx),
        SettingsPane::Permissions => super::permissions::PermissionsSection::new(cx),
        SettingsPane::Account => super::account::AccountSection::new(cx),
    }
}

fn nav_row(mtm: MainThreadMarker, pane: SettingsPane) -> NavRow {
    let tile = Surface::new(mtm, Fill::Result { selected: false }, radius::CONTROL);
    let name = label(mtm, pane.title(), text::BODY, Face::Ui, Color::Ink2);
    tile.addSubview(&name);
    NavRow { pane, tile, name }
}

/// A clear scroll view whose scroller shows only while scrolling.
fn scroll_view(mtm: MainThreadMarker) -> Retained<NSScrollView> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(BODY_WIDTH, 400.0));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll
}
