//! The settings page, on the page sheet beside the sidebar.
//!
//! The panes, their groups, the search and the layout are `model::settings_page`.
//! A search field heads the list of panes down the left. Typing in it keeps only
//! the panes that hold what you typed and turns to the first. The pane you picked
//! shows on the right under its title, in a column that scrolls when the window
//! is short. Done, at the foot of the list, or Escape leaves, and the arrow keys
//! walk the list. `mac::controller::cover` hosts the view in the window.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSSearchField, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::stack::Stack;
use super::stage::{ButtonLook, ButtonViews, Stage, StageEvent, StageKey};
use super::{BODY_WIDTH, Cx, Flipped, Section};
use crate::mac::style::{animate, color, font, label, ns_rect, place_label, set_text};
use crate::mac::views::{Fill, Surface};
use crate::mac::{CoverHost, CoverPage};
use crate::model::layout::Rect;
use crate::model::settings_page::{
    NavItem, ROW_HEIGHT, SettingsHeights, SettingsLayout, SettingsPane, TITLE_HEIGHT, nav_items,
};
use crate::tokens::{Color, Face, motion, radius, space, text};

/// The target id of Done. Rows use their pane's index.
const DONE: usize = 100;

/// One row in the list of panes.
struct NavRow {
    pane: SettingsPane,
    tile: Retained<Surface>,
    name: Retained<NSTextField>,
}

/// A group's header in the list.
struct NavHeader {
    group: crate::model::settings_page::SettingsGroup,
    name: Retained<NSTextField>,
}

/// The settings page, while it covers a browser window.
pub(super) struct SettingsPage {
    /// Holds the targets of the sections' controls, which hold them only weakly.
    _cx: Rc<Cx>,
    host: CoverHost,
    stage: Retained<Stage>,
    search: Retained<NSSearchField>,
    headers: Vec<NavHeader>,
    rows: Vec<NavRow>,
    title: Retained<NSTextField>,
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
        let shown = SettingsPane::shown();
        let sections: Vec<(SettingsPane, Rc<dyn Section>)> = shown
            .iter()
            .map(|pane| (*pane, section(&cx, &host, *pane)))
            .collect();
        let rows = shown.iter().map(|pane| nav_row(mtm, *pane)).collect();
        let headers = nav_items(&shown, "")
            .into_iter()
            .filter_map(|item| match item {
                NavItem::Header(group) => Some(NavHeader {
                    group,
                    name: cx.label(group.header().unwrap_or(""), text::CAPTION, Color::Ink3),
                }),
                NavItem::Pane(_) => None,
            })
            .collect();
        let this = Rc::new(Self {
            search: search_field(mtm),
            title: cx.label("", text::HEADING, Color::Ink),
            scroll: scroll_view(mtm),
            document: Flipped::new(mtm),
            done: stage.button(mtm, DONE, ButtonLook::Quiet, &stage),
            pane: Cell::new(SettingsPane::default()),
            closed: Cell::new(false),
            sections,
            headers,
            rows,
            stage,
            host,
            _cx: Rc::clone(&cx),
        });
        set_text(&this.done.name, "Done");
        this.stage.addSubview(&this.search);
        this.stage.addSubview(&this.title);
        for header in &this.headers {
            this.stage.addSubview(&header.name);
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
        this.stage.scroll_with(&this.scroll);

        let weak = Rc::downgrade(&this);
        cx.on_action(&this.search, move || {
            if let Some(this) = weak.upgrade() {
                this.searched();
            }
        });
        let weak = Rc::downgrade(&this);
        cx.set_relayout(move || {
            if let Some(this) = weak.upgrade() {
                this.layout();
            }
        });
        let weak = Rc::downgrade(&this);
        cx.set_reload(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh();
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
                StageEvent::Key(StageKey::Up) => this.select(this.step(false)),
                StageEvent::Key(StageKey::Down) => this.select(this.step(true)),
                StageEvent::Key(StageKey::Return) => {}
            }
        });
        this
    }

    /// Covers the window, on `pane`.
    pub(super) fn show(&self, pane: SettingsPane) {
        self.set_pane(pane);
        if !self.host.show(&self.stage, CoverPage::Settings) {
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
        if let Some(section) = self.section() {
            section.refresh();
        }
        self.layout();
    }

    /// What the search field holds.
    fn query(&self) -> String {
        self.search.stringValue().to_string()
    }

    /// The panes the list shows for the search, in order.
    fn listed(&self) -> Vec<SettingsPane> {
        nav_items(&SettingsPane::shown(), &self.query())
            .into_iter()
            .filter_map(|item| match item {
                NavItem::Pane(pane) => Some(pane),
                NavItem::Header(_) => None,
            })
            .collect()
    }

    /// The pane after or before the one showing, among those listed.
    fn step(&self, down: bool) -> SettingsPane {
        let listed = self.listed();
        let now = self.pane.get();
        let at = listed.iter().position(|p| *p == now);
        let next = match (at, down) {
            (Some(i), true) => listed.get(i + 1),
            (Some(i), false) => i.checked_sub(1).and_then(|i| listed.get(i)),
            (None, _) => listed.first(),
        };
        next.copied().unwrap_or(now)
    }

    /// Filters the list as the search changes, and turns to the first pane found.
    fn searched(&self) {
        let listed = self.listed();
        if let Some(first) = listed
            .first()
            .filter(|_| !listed.contains(&self.pane.get()))
        {
            self.select(*first);
        }
        tracing::debug!(found = listed.len(), "settings searched");
        self.layout();
    }

    /// Shows another pane, fading it in.
    fn select(&self, pane: SettingsPane) {
        if pane == self.pane.get() {
            return;
        }
        self.set_pane(pane);
        for view in [&*self.title as &NSView, &*self.scroll] {
            view.setAlphaValue(0.0);
            animate(motion::FAST, || view.setAlphaValue(1.0));
        }
        tracing::debug!(?pane, "settings pane");
    }

    /// Shows a pane's title and body, with no motion.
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
        self.scroll
            .contentView()
            .scrollToPoint(NSPoint::new(0.0, 0.0));
        self.layout();
    }

    fn section(&self) -> Option<&Rc<dyn Section>> {
        let pane = self.pane.get();
        self.sections
            .iter()
            .find(|(p, _)| *p == pane)
            .map(|(_, s)| s)
    }

    fn layout(&self) {
        let size = self.stage.bounds().size;
        let items = nav_items(&SettingsPane::shown(), &self.query());
        let heights = SettingsHeights {
            title: TITLE_HEIGHT,
            done: self.done.width(),
        };
        let l = SettingsLayout::new(size.width, size.height, heights, items.len());

        self.search.setFrame(ns_rect(l.search));
        for header in &self.headers {
            header.name.setHidden(true);
        }
        for row in &self.rows {
            row.tile.setHidden(true);
        }
        for (i, item) in items.iter().enumerate() {
            let r = l.line(i);
            match item {
                NavItem::Header(group) => {
                    if let Some(header) = self.headers.iter().find(|h| h.group == *group) {
                        header.name.setHidden(false);
                        // Sits low in its line, close to the rows it heads.
                        header.name.setFrame(ns_rect(Rect::new(
                            r.x + space::S12,
                            r.y + r.height - text::CAPTION.line - space::S4,
                            r.width - space::S12,
                            text::CAPTION.line,
                        )));
                    }
                }
                NavItem::Pane(pane) => {
                    if let Some(row) = self.rows.iter().find(|row| row.pane == *pane) {
                        row.tile.setHidden(false);
                        row.tile.setFrame(ns_rect(r));
                        place_label(
                            &row.name,
                            space::S12,
                            r.width - 2.0 * space::S12,
                            ROW_HEIGHT,
                        );
                    }
                }
            }
        }
        self.title.setFrame(ns_rect(l.title));
        // Quiet buttons line their words up with the list's words.
        self.done
            .place(l.done.x + space::S12 - space::S24, l.done.y, l.done.width);

        // Room for the scroller beside the body, so it never covers a control.
        let scroll = Rect {
            width: l.body.width + space::S16,
            ..l.body
        };
        self.scroll.setFrame(ns_rect(scroll));
        if let Some(section) = self.section() {
            section.fit();
            section.view().setFrameOrigin(NSPoint::new(0.0, 0.0));
        }
        let height = self.section().map_or(0.0, |s| s.view().frame().size.height);
        // A bottom margin, so the last card does not sit on the window edge.
        self.document
            .setFrameSize(NSSize::new(BODY_WIDTH, height + space::S48));
    }
}

/// The section that fills a pane.
fn section(cx: &Rc<Cx>, host: &CoverHost, pane: SettingsPane) -> Rc<dyn Section> {
    match pane {
        SettingsPane::General => super::general::general(cx),
        SettingsPane::Appearance => super::appearance::AppearanceSection::new(cx),
        SettingsPane::Tabs => super::tabs::TabsSection::new(cx),
        SettingsPane::Agents => super::agents::AgentsSection::new(cx),
        SettingsPane::Privacy => Stack::new(
            cx,
            vec![
                (
                    None,
                    super::privacy::PrivacySection::new(cx) as Rc<dyn Section>,
                ),
                (
                    Some("Site permissions"),
                    super::permissions::PermissionsSection::new(cx),
                ),
            ],
        ),
        SettingsPane::Passwords => super::passwords::PasswordsSection::new(cx, host),
        SettingsPane::Import => super::import::ImportSection::new(cx),
        SettingsPane::Shortcuts => super::shortcuts::ShortcutsSection::new(cx),
        SettingsPane::Tailors => super::tailors::TailorsSection::new(cx),
        SettingsPane::Account => super::account::AccountSection::new(cx),
        SettingsPane::About => super::about::AboutSection::new(cx),
    }
}

fn nav_row(mtm: MainThreadMarker, pane: SettingsPane) -> NavRow {
    let tile = Surface::new(mtm, Fill::Result { selected: false }, radius::CONTROL);
    let name = label(mtm, pane.title(), text::BODY, Face::Ui, Color::Ink2);
    tile.addSubview(&name);
    NavRow { pane, tile, name }
}

/// The field that searches the list, sending each change as it is typed.
fn search_field(mtm: MainThreadMarker) -> Retained<NSSearchField> {
    let field = NSSearchField::initWithFrame(NSSearchField::alloc(mtm), NSRect::ZERO);
    field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
    field.setPlaceholderString(Some(&NSString::from_str("Search settings")));
    field.setSendsSearchStringImmediately(true);
    field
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
