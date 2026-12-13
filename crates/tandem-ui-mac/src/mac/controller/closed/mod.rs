//! Closed tabs: the Closed row at the bottom of the tab list, the list it
//! unfolds upward with its search, the list in the command bar,
//! reopening or removing one tab, forgetting tabs kept past their time, and noting who
//! closed each tab so all of them can say.
//!
//! [`crate::model::browser`] keeps the closed tabs and their order, and
//! [`crate::model::closed_panel`] the panel's state and geometry. This draws the
//! panel and applies its clicks. Your closes stay in ink. A tab an agent closed
//! has its line in mono, in the accent: the agent's voice.

mod keep;
mod row;
mod row_views;
mod search;
mod unfold;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::SystemTime;

use crate::model::ClosedEntry;
use crate::model::closed_panel::{
    ClosedHit, ClosedLayout, ClosedLine, ClosedPanel, ago, closed_height, closed_layout,
    empty_label, row_line,
};

use self::row_views::{RowViews, build_row, frame_row};

use super::*;
use crate::tokens::motion;

/// How long the list takes to unfold or fold away: the brand's `layout` motion,
/// since the tab list moves to give it room.
pub(super) const UNFOLD_DURATION: f64 = motion::LAYOUT_MIN;

/// The Closed panel: its state and its views. Hidden while closed.
pub(super) struct ClosedPanelViews {
    model: ClosedPanel,
    /// Paper, as the sidebar, so the tab list does not show through. It clips,
    /// so the list slides out of the Closed row as it grows.
    root: Retained<Surface>,
    /// The hairline at the top, between the tabs and the list.
    rule: Retained<Surface>,
    list: Retained<Surface>,
    empty: Retained<NSTextField>,
    groups: Vec<Retained<NSTextField>>,
    rows: HashMap<TabId, RowViews>,
    /// What the pointer is over, for the remove button's own fill.
    hover: Cell<Option<ClosedHit>>,
    /// Put the keys in the search once the field shows, as ⇧⌘Y asks.
    focus_next: Cell<bool>,
    /// The panel shows, or is unfolding. False once it starts to fold, so a
    /// fold that finishes late never hides a panel opened again.
    shown: Rc<Cell<bool>>,
    /// The curve the next render moves the tab list with.
    ease: Cell<Option<Ease>>,
    /// The panel's frame in the sidebar, as last applied.
    frame: Cell<Rect>,
    /// The entries last synced, for frames and clicks between renders.
    entries: Vec<ClosedEntry>,
    /// The search field at the list's top.
    search: search::Search,
    /// The Closed row at the bottom of the tab list.
    row: row::ClosedRow,
    /// How many tabs are closed, found or not, for the row.
    total: usize,
    /// How long a closed tab is kept.
    keep: Cell<keep::Keep>,
}

impl ClosedPanelViews {
    /// Builds the panel over the sidebar's tab list. Its pointer events reach the
    /// controller with [`Source::Closed`].
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        parent: &NSView,
    ) -> Self {
        let root = Surface::new(mtm, Fill::Paper, 0.0);
        root.set_clips(true);
        root.setHidden(true);
        parent.addSubview(&root);
        let rule = Surface::new(mtm, Fill::Separator, 0.0);
        root.addSubview(&rule);
        let list = Surface::new(mtm, Fill::Clear, 0.0);
        list.set_clips(true);
        root.addSubview(&list);
        // An empty state, so the serif.
        let empty = label(
            mtm,
            "Nothing closed yet",
            text::BODY,
            Face::Display,
            Color::Ink3,
        );
        center_text(&empty);
        list.addSubview(&empty);
        // Over the list, under the search: takes the pointer for the rows.
        let events = EventView::new(mtm, Source::Closed, true, false);
        events.set_handler(handler(controller));
        events.track_pointer();
        events.setAutoresizingMask(fill_mask());
        root.addSubview(&events);
        // Over the events view, which takes every click on itself.
        let search = search::Search::new(mtm, controller, &root);
        let row = row::ClosedRow::new(mtm, controller, parent);
        Self {
            model: ClosedPanel::default(),
            root,
            rule,
            list,
            empty,
            groups: Vec::new(),
            rows: HashMap::new(),
            hover: Cell::new(None),
            focus_next: Cell::new(false),
            shown: Rc::new(Cell::new(false)),
            ease: Cell::new(None),
            frame: Cell::new(Rect::default()),
            entries: Vec::new(),
            search,
            row,
            total: 0,
            keep: Cell::new(keep::Keep::default()),
        }
    }

    /// Creates and removes rows and sets every text. No frames.
    fn sync(&mut self, mtm: MainThreadMarker, entries: Vec<ClosedEntry>, total: usize, row: bool) {
        let open = self.model.is_open();
        self.total = total;
        self.row.sync(row && (total > 0 || open), total, open);
        if !open {
            self.search.reset();
            if !row {
                // No sidebar to fold into: the tabs run along the top, or it hid.
                self.shown.set(false);
                self.root.setHidden(true);
            }
            return;
        }
        self.rows.retain(|tab, row| {
            let keep = entries.iter().any(|e| e.tab == *tab);
            if !keep {
                row.root.removeFromSuperview();
            }
            keep
        });
        let now = SystemTime::now();
        for entry in &entries {
            let list = &self.list;
            let row = self
                .rows
                .entry(entry.tab)
                .or_insert_with(|| build_row(mtm, list));
            set_text(&row.title, &entry.title);
            set_text(&row.line, &row_line(entry));
            set_text(
                &row.age,
                &ago(now.duration_since(entry.closed_at).unwrap_or_default()),
            );
            let agent = entry.by_agent();
            if row.agent.replace(agent) != agent {
                let face = if agent { Face::Mono } else { Face::Ui };
                row.line.setFont(Some(&font(mtm, text::SMALL, face)));
            }
            let tint = if agent { Color::Accent } else { Color::Ink3 };
            row.line.setTextColor(Some(&color(tint)));
        }
        let groups = entries
            .iter()
            .map(|e| e.space_name.as_deref())
            .fold(Vec::new(), |mut seen, n| {
                if !seen.contains(&n) {
                    seen.push(n);
                }
                seen
            })
            .len();
        while self.groups.len() < groups {
            let header = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
            self.list.addSubview(&header);
            self.groups.push(header);
        }
        set_text(&self.empty, empty_label(!self.model.query().is_empty()));
        self.empty.setHidden(!entries.is_empty());
        self.entries = entries;
        self.update_hover();
    }

    /// The panel's layout in a panel `width` by `height`.
    fn layout(&self, width: f64, height: f64) -> ClosedLayout {
        closed_layout(&self.entries, width, height, self.model.scroll())
    }

    /// Frames everything inside the panel for a panel the size of `frame`.
    fn layout_inside(&self, frame: Rect) {
        let layout = self.layout(frame.width, frame.height);
        // Inset as the tab list's own hairline.
        let inset = crate::model::layout::SIDEBAR_PAD + space::S8;
        self.rule.setFrame(ns_rect(Rect::new(
            inset,
            0.0,
            (frame.width - 2.0 * inset).max(0.0),
            HAIRLINE,
        )));
        self.search.place(layout.search);
        self.list.setFrame(ns_rect(layout.list));
        place_label(
            &self.empty,
            0.0,
            layout.list.width,
            layout.list.height.min(160.0),
        );
        let mut headers = self.groups.iter();
        for header in &self.groups {
            header.setHidden(true);
        }
        for (line, rect) in &layout.lines {
            match line {
                ClosedLine::Group(name) => {
                    if let Some(header) = headers.next() {
                        set_text(header, name);
                        header.setHidden(false);
                        header.setFrame(ns_rect(Rect::new(
                            rect.x + space::S8,
                            rect.y + rect.height - text::CAPTION.line - space::S4,
                            rect.width - space::S8,
                            text::CAPTION.line,
                        )));
                    }
                }
                ClosedLine::Row(tab, button) => {
                    if let Some(row) = self.rows.get(tab) {
                        frame_row(row, *rect, *button);
                    }
                }
            }
        }
    }

    /// Tracks the pointer: the row under it takes the highlight. Returns what a
    /// press landed on.
    fn pointer(&mut self, kind: Pointer, x: f64, y: f64) -> Option<ClosedHit> {
        let frame = self.frame.get();
        let layout = self.layout(frame.width, frame.height);
        let hit = match kind {
            Pointer::Exited => None,
            _ => layout.hit(x, y),
        };
        let row = hit
            .and_then(ClosedHit::tab)
            .and_then(|t| layout.row_index(t));
        let moved = self.model.hover(row);
        if self.hover.replace(hit) != hit || moved {
            self.update_hover();
        }
        (kind == Pointer::Down).then_some(hit).flatten()
    }

    /// The highlighted row's tab, if any.
    fn highlighted(&self) -> Option<TabId> {
        let frame = self.frame.get();
        let index = self.model.highlighted(self.entries.len())?;
        self.layout(frame.width, frame.height).row_tab(index)
    }

    /// Moves the highlight with an arrow key and scrolls it into view.
    fn step(&mut self, down: bool) {
        let Some(index) = self.model.step(down, self.entries.len()) else {
            return;
        };
        let frame = self.frame.get();
        let layout = self.layout(frame.width, frame.height);
        if let Some(rect) = layout.row_rect(index) {
            // The first row brings its space's name with it.
            let top = if index == 0 { rect.y.min(0.0) } else { rect.y };
            if self.model.reveal(top, rect.max_y(), layout.list.height) {
                self.apply_frames(frame);
            }
        }
        self.update_hover();
    }

    /// Fills, and the remove button in place of the age, on the highlighted row.
    fn update_hover(&self) {
        let hover = self.hover.get();
        let lit = self.highlighted();
        for (tab, row) in &self.rows {
            let over = lit == Some(*tab);
            row.root.set_fill(Fill::Row {
                selected: false,
                hovered: over,
            });
            row.title
                .setTextColor(Some(&color(if over { Color::Ink } else { Color::Ink2 })));
            row.button.setHidden(!over);
            row.button.set_fill(Fill::Tool {
                hovered: hover == Some(ClosedHit::Remove(*tab)),
            });
            row.age.setHidden(over);
        }
    }
}

impl State {
    /// Opens or closes the Closed panel, as the Closed row does. Opening puts
    /// the keys in its search.
    pub(super) fn toggle_closed_panel(&mut self) {
        let duration = self.fold_closed_panel();
        self.render(duration);
    }

    /// Opens or closes the panel, and asks for the keys in its search once it
    /// shows. Returns how long the list takes to unfold.
    fn fold_closed_panel(&mut self) -> f64 {
        self.closed.model.toggle();
        let open = self.closed.model.is_open();
        tracing::debug!(open, "closed panel");
        self.closed.focus_next.set(open);
        // Ease out as the list comes in, ease in as it leaves.
        self.closed
            .ease
            .set(Some(if open { Ease::Out } else { Ease::In }));
        UNFOLD_DURATION
    }

    /// A private window's Closed list sits on its deeper paper, as its sidebar does.
    pub(super) fn closed_on_private_paper(&self) {
        self.closed.root.set_fill(Fill::PrivatePaper);
    }

    /// The curve for this render when the Closed list folds or unfolds.
    pub(super) fn closed_ease(&self) -> Option<Ease> {
        self.closed.take_ease()
    }

    /// Shows the closed tabs, ⇧⌘Y: the Closed panel when the sidebar shows, or
    /// the list in the command bar when it is hidden or along the top.
    pub(super) fn show_closed_tabs(&mut self) -> f64 {
        if self.sidebar.is_visible() && !self.on_top() {
            return self.fold_closed_panel();
        }
        tracing::debug!(
            count = self.browser.closed_entries().len(),
            "closed tabs list"
        );
        self.command.open(CommandMode::Closed, &self.browser);
        0.0
    }

    /// Fills the panel's rows from the closed tabs. Part of the render pass.
    pub(super) fn sync_closed_panel(&mut self) {
        if self.on_top() {
            self.closed.model.close();
        }
        let entries = if self.closed.model.is_open() {
            self.closed.model.filter(self.browser.closed_entries())
        } else {
            Vec::new()
        };
        let total = self.browser.closed_tab_count();
        let row = !self.on_top() && self.sidebar.is_visible();
        self.closed.sync(self.mtm, entries, total, row);
        if self.closed.focus_next.take() && self.closed.model.is_open() {
            self.closed.search.focus();
        }
    }

    /// How tall the open list is, given `room`, the tab list's height. Nothing
    /// while it is folded away.
    pub(super) fn closed_list_height(&self, width: f64, room: f64) -> f64 {
        if !self.closed.model.is_open() {
            return 0.0;
        }
        closed_height(&self.closed.entries, width, room)
    }

    /// Frames the list above the Closed row, at `frame` in sidebar coordinates.
    pub(super) fn apply_closed_frames(&self, frame: Rect) {
        self.closed.apply_frames(frame);
    }

    /// A pointer event on the panel.
    pub(super) fn closed_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let pressed = self.closed.pointer(kind, x, y);
        let over = self.closed.hover.get().and_then(ClosedHit::tab);
        self.aim_closed_ahead(over);
        match pressed {
            Some(ClosedHit::Row(tab)) => {
                self.reopen_picked(tab);
                self.render(ROWS_DURATION);
            }
            Some(ClosedHit::Remove(tab)) => {
                self.forget_picked(tab);
                self.render(ROWS_DURATION);
            }
            None => {}
        }
        true
    }

    /// Scrolls the panel's list.
    pub(super) fn closed_scroll(&mut self, dy: f64) -> bool {
        let frame = self.closed.frame.get();
        let max = self.closed.layout(frame.width, frame.height).max_scroll();
        if self.closed.model.scroll_by(dy, max) {
            self.apply_closed_frames(frame);
        }
        true
    }

    /// The URL a closed tab in the panel was on, and the space it closed in.
    pub(super) fn closed_url(&self, tab: TabId) -> Option<(String, SpaceId)> {
        self.closed
            .entries
            .iter()
            .find(|e| e.tab == tab)
            .map(|e| (e.url.clone(), e.space))
    }

    /// Reopens one closed tab, from the panel or the command bar, in its own
    /// space. Its page loads again from its URL.
    pub(super) fn reopen_picked(&mut self, tab: TabId) {
        if self.browser.reopen_one(tab).is_none() {
            tracing::info!(%tab, "closed tab no longer in the list");
        }
    }

    /// Removes one closed tab from the list, from the panel or the command bar.
    /// It is gone for good: no reopen brings it back.
    pub(super) fn forget_picked(&mut self, tab: TabId) {
        if !self.browser.forget_closed(tab) {
            tracing::info!(%tab, "closed tab no longer in the list");
        }
    }

    /// ⌘⌫ in the panel's search: removes the highlighted row. False when no row
    /// is highlighted, so the field deletes as usual.
    pub(super) fn forget_highlighted_closed(&mut self) -> bool {
        let Some(tab) = self.closed.highlighted() else {
            return false;
        };
        self.forget_picked(tab);
        self.render(ROWS_DURATION);
        true
    }

    /// Notes that auto-archive closed these tabs.
    pub(super) fn note_archived(&mut self, tabs: &[TabId]) {
        self.browser.mark_archived(tabs);
    }

    /// Notes that an agent closed a tab it opened.
    pub(super) fn note_agent_closed(&mut self, tab: TabId) {
        self.browser.mark_closed_by_agent(tab);
    }
}
