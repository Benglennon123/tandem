//! Closed tabs: the Closed row at the bottom of the tab list, the list it
//! unfolds upward with its search, the list in the command bar,
//! reopening one tab, forgetting tabs kept past their time, and noting who
//! closed each tab so all of them can say.
//!
//! [`crate::model::browser`] keeps the closed tabs and their order, and
//! [`crate::model::closed_panel`] the panel's state and geometry. This draws the
//! panel and applies its clicks. Your closes stay in ink. A tab an agent closed
//! has its line in mono, in the accent: the agent's voice.

mod keep;
mod row;
mod search;

use std::cell::Cell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::model::ClosedEntry;
use crate::model::closed_panel::{
    CLOSED_ACTION, CLOSED_AGE_WIDTH, ClosedHit, ClosedLayout, ClosedLine, ClosedPanel, ago,
    closed_height, closed_layout, empty_label, row_line,
};

use super::*;

/// Top of a row's title.
const TITLE_Y: f64 = 3.0;
/// Top of a row's second line.
const LINE_Y: f64 = 19.0;

/// Views for one closed tab's row.
struct RowViews {
    root: Retained<Surface>,
    title: Retained<NSTextField>,
    line: Retained<NSTextField>,
    /// The line is in the agent's voice now.
    agent: Cell<bool>,
    age: Retained<NSTextField>,
    button: Retained<Surface>,
}

/// The Closed panel: its state and its views. Hidden while closed.
pub(super) struct ClosedPanelViews {
    model: ClosedPanel,
    root: Retained<EventView>,
    /// The hairline at the top, between the tabs and the list.
    rule: Retained<Surface>,
    list: Retained<Surface>,
    empty: Retained<NSTextField>,
    groups: Vec<Retained<NSTextField>>,
    rows: HashMap<TabId, RowViews>,
    hover: Cell<Option<ClosedHit>>,
    /// The panel's frame in the sidebar, as last applied.
    frame: Cell<Rect>,
    /// The entries last synced, for frames and clicks between renders.
    entries: Vec<ClosedEntry>,
    /// The search field under the header.
    search: search::Search,
    /// The Closed row at the bottom of the tab list.
    row: row::ClosedRow,
    /// How many tabs are closed, found or not, for the row.
    total: usize,
    /// How long a closed tab is kept. `None` until tandem quits.
    keep: Cell<Option<Duration>>,
}

impl ClosedPanelViews {
    /// Builds the panel over the sidebar's tab list. Its pointer events reach the
    /// controller with [`Source::Closed`].
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        parent: &NSView,
    ) -> Self {
        let root = EventView::new(mtm, Source::Closed, true, false);
        root.set_handler(handler(controller));
        root.track_pointer();
        root.setHidden(true);
        parent.addSubview(&root);
        // Paper, as the sidebar, so the tab list does not show through.
        let bg = Surface::new(mtm, Fill::Paper, 0.0);
        bg.setAutoresizingMask(fill_mask());
        root.addSubview(&bg);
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
        // Over the panel, which takes every click on itself.
        let search = search::Search::new(mtm, controller, parent);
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
            frame: Cell::new(Rect::default()),
            entries: Vec::new(),
            search,
            row,
            total: 0,
            keep: Cell::new(None),
        }
    }

    /// Creates and removes rows and sets every text. No frames.
    fn sync(&mut self, mtm: MainThreadMarker, entries: Vec<ClosedEntry>, total: usize, row: bool) {
        let open = self.model.is_open();
        self.total = total;
        self.row.sync(row && (total > 0 || open), total, open);
        self.root.setHidden(!open);
        self.search.set_shown(open);
        if !open {
            return;
        }
        self.rows.retain(|tab, row| {
            let keep = entries.iter().any(|e| e.tab == *tab);
            if !keep {
                row.root.removeFromSuperview();
            }
            keep
        });
        let now = Instant::now();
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
                &ago(now.saturating_duration_since(entry.closed_at)),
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

    /// Frames the panel at `frame`, in sidebar coordinates.
    fn apply_frames(&self, frame: Rect) {
        self.frame.set(frame);
        self.root.setFrame(ns_rect(frame));
        if !self.model.is_open() {
            return;
        }
        let layout = self.layout(frame.width, frame.height);
        // Inset as the tab list's own hairline.
        let inset = crate::model::layout::SIDEBAR_PAD + space::S8;
        self.rule.setFrame(ns_rect(Rect::new(
            inset,
            0.0,
            (frame.width - 2.0 * inset).max(0.0),
            HAIRLINE,
        )));
        let s = layout.search;
        self.search
            .place(Rect::new(frame.x + s.x, frame.y + s.y, s.width, s.height));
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

    /// Tracks the pointer. Returns what a press landed on.
    fn pointer(&self, kind: Pointer, x: f64, y: f64) -> Option<ClosedHit> {
        let frame = self.frame.get();
        let hit = match kind {
            Pointer::Exited => None,
            _ => self.layout(frame.width, frame.height).hit(x, y),
        };
        if self.hover.replace(hit) != hit {
            self.update_hover();
        }
        (kind == Pointer::Down).then_some(hit).flatten()
    }

    /// Hover fills, and the reopen button in place of the age on the row under
    /// the pointer.
    fn update_hover(&self) {
        let hover = self.hover.get();
        for (tab, row) in &self.rows {
            let over = hover.and_then(ClosedHit::tab) == Some(*tab);
            row.root.set_fill(Fill::Row {
                selected: false,
                hovered: over,
            });
            row.title
                .setTextColor(Some(&color(if over { Color::Ink } else { Color::Ink2 })));
            row.button.setHidden(!over);
            row.button.set_fill(Fill::Tool {
                hovered: hover == Some(ClosedHit::Reopen(*tab)),
            });
            row.age.setHidden(over);
        }
    }
}

fn build_row(mtm: MainThreadMarker, parent: &NSView) -> RowViews {
    let root = Surface::new(
        mtm,
        Fill::Row {
            selected: false,
            hovered: false,
        },
        radius::ROW,
    );
    // Settled: the title a step quieter than an open tab's, until hovered.
    let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
    root.addSubview(&title);
    let line = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    root.addSubview(&line);
    let age = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    age.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    root.addSubview(&age);
    let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    let icon = symbol_view(
        mtm,
        "arrow.uturn.backward",
        ICON_TINY,
        Weight::Medium,
        Color::Ink2,
    );
    icon.setFrame(ns_rect(Rect::new(0.0, 0.0, CLOSED_ACTION, CLOSED_ACTION)));
    button.addSubview(&icon);
    button.setToolTip(Some(&NSString::from_str("Reopen")));
    button.setHidden(true);
    root.addSubview(&button);
    parent.addSubview(&root);
    RowViews {
        root,
        title,
        line,
        agent: Cell::new(false),
        age,
        button,
    }
}

/// Frames one row at `rect` in the list, its button at `button`.
fn frame_row(row: &RowViews, rect: Rect, button: Rect) {
    row.root.setFrame(ns_rect(rect));
    let text_w = (rect.width - space::S8 - CLOSED_AGE_WIDTH - space::S8).max(0.0);
    row.title.setFrame(ns_rect(Rect::new(
        space::S8,
        TITLE_Y,
        text_w,
        text::BODY.line,
    )));
    row.line.setFrame(ns_rect(Rect::new(
        space::S8,
        LINE_Y,
        text_w,
        text::SMALL.line,
    )));
    place_label(
        &row.age,
        rect.width - space::S8 - CLOSED_AGE_WIDTH,
        CLOSED_AGE_WIDTH,
        rect.height,
    );
    row.button.setFrame(ns_rect(Rect::new(
        button.x - rect.x,
        button.y - rect.y,
        button.width,
        button.height,
    )));
}

impl State {
    /// Opens or closes the Closed panel, as the Closed row does. Opening puts
    /// the keys in its search.
    pub(super) fn toggle_closed_panel(&mut self) {
        self.closed.model.toggle();
        let open = self.closed.model.is_open();
        tracing::debug!(open, "closed panel");
        self.render(ROWS_DURATION);
        if open {
            self.closed.search.focus();
        }
    }

    /// Shows the closed tabs, ⇧⌘Y: the Closed panel when the sidebar shows, or
    /// the list in the command bar when it is hidden or along the top.
    pub(super) fn show_closed_tabs(&mut self) -> f64 {
        if self.sidebar.is_visible() && !self.on_top() {
            self.closed.model.toggle();
            return ROWS_DURATION;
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
        match self.closed.pointer(kind, x, y) {
            Some(ClosedHit::Row(tab) | ClosedHit::Reopen(tab)) => {
                self.reopen_picked(tab);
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

    /// Reopens one closed tab, from the panel or the command bar, in its own
    /// space. Its page loads again from its URL.
    pub(super) fn reopen_picked(&mut self, tab: TabId) {
        if self.browser.reopen_one(tab).is_none() {
            tracing::info!(%tab, "closed tab no longer in the list");
        }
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
