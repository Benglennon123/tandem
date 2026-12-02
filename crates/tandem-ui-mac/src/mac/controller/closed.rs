//! Closed tabs: the Closed panel the bin in the bottom bar opens over the tab
//! list, the list in the command bar, reopening one tab, and noting who closed
//! each tab so both can say.
//!
//! [`crate::model::browser`] keeps the closed tabs and their order, and
//! [`crate::model::closed_panel`] the panel's state and geometry. This draws the
//! panel and applies its clicks. Your closes stay in ink. A tab an agent closed
//! has its line in mono, in the accent: the agent's voice.

use std::cell::Cell;
use std::collections::HashMap;
use std::time::Instant;

use crate::model::ClosedEntry;
use crate::model::closed_panel::{
    CLOSED_ACTION, CLOSED_AGE_WIDTH, ClosedHit, ClosedLayout, ClosedLine, ClosedPanel, ago,
    closed_layout, count_label, row_line,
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
    back: Retained<Surface>,
    title: Retained<NSTextField>,
    count: Retained<NSTextField>,
    list: Retained<Surface>,
    empty: Retained<NSTextField>,
    groups: Vec<Retained<NSTextField>>,
    rows: HashMap<TabId, RowViews>,
    hover: Cell<Option<ClosedHit>>,
    /// The panel's frame in the sidebar, as last applied.
    frame: Cell<Rect>,
    /// The entries last synced, for frames and clicks between renders.
    entries: Vec<ClosedEntry>,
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
        let back = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
        let chevron = symbol_view(
            mtm,
            "chevron.left",
            ICON_TINY + 2.0,
            Weight::Medium,
            Color::Ink2,
        );
        chevron.setFrame(ns_rect(Rect::new(
            0.0,
            0.0,
            CLOSED_ACTION + 4.0,
            CLOSED_ACTION + 4.0,
        )));
        back.addSubview(&chevron);
        back.setToolTip(Some(&NSString::from_str("Back to tabs")));
        root.addSubview(&back);
        let style = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let title = label(mtm, "Closed", style, Face::Ui, Color::Ink);
        root.addSubview(&title);
        let count = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
        count.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        root.addSubview(&count);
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
        Self {
            model: ClosedPanel::default(),
            root,
            back,
            title,
            count,
            list,
            empty,
            groups: Vec::new(),
            rows: HashMap::new(),
            hover: Cell::new(None),
            frame: Cell::new(Rect::default()),
            entries: Vec::new(),
        }
    }

    /// Creates and removes rows and sets every text. No frames.
    fn sync(&mut self, mtm: MainThreadMarker, entries: Vec<ClosedEntry>) {
        self.root.setHidden(!self.model.is_open());
        if !self.model.is_open() {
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
        set_text(&self.count, &count_label(entries.len()));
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
        self.back.setFrame(ns_rect(layout.back));
        let t = layout.title;
        place_label(&self.title, t.x, t.width, t.height);
        let c = layout.count;
        place_label(&self.count, c.x, c.width, c.height);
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
        self.back.set_fill(Fill::Tool {
            hovered: hover == Some(ClosedHit::Back),
        });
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
    /// True while the Closed panel covers the tab list.
    pub(super) fn closed_panel_open(&self) -> bool {
        self.closed.model.is_open()
    }

    /// Opens or closes the Closed panel, as the bin does.
    pub(super) fn toggle_closed_panel(&mut self) {
        self.closed.model.toggle();
        tracing::debug!(open = self.closed.model.is_open(), "closed panel");
        self.render(ROWS_DURATION);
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
            self.browser.closed_entries()
        } else {
            Vec::new()
        };
        self.closed.sync(self.mtm, entries);
    }

    /// Frames the panel over the tab list, at `frame` in sidebar coordinates.
    pub(super) fn apply_closed_frames(&self, frame: Rect) {
        self.closed.apply_frames(frame);
    }

    /// A pointer event on the panel.
    pub(super) fn closed_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        match self.closed.pointer(kind, x, y) {
            Some(ClosedHit::Back) => self.toggle_closed_panel(),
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
