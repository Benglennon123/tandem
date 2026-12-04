//! The Downloads card's views: "Open folder" and "Clear" on the top line, then
//! a row per download. The card around it is `Ui::downloads_card`.

use std::cell::Cell;
use std::collections::HashMap;
use std::time::SystemTime;

use objc2_app_kit::NSTextAlignment;

use super::super::*;
use super::row_views::RowViews;
use crate::model::downloads::list::{DownloadsHit, DownloadsLayout, downloads_layout};
use crate::model::downloads::{DownloadId, Downloads};

/// The list's views, filling the card.
pub(super) struct ListViews {
    /// Clear over the card's sheet. It clips the scrolled rows.
    pub(super) root: Retained<Surface>,
    folder: Retained<NSTextField>,
    clear: Retained<NSTextField>,
    list: Retained<Surface>,
    empty: Retained<NSTextField>,
    rows: HashMap<DownloadId, RowViews>,
    /// What the pointer is over.
    hover: Cell<Option<DownloadsHit>>,
    /// The size last laid out, for clicks and scrolls between renders.
    size: Cell<(f64, f64)>,
}

impl ListViews {
    /// Builds the list in `parent`, the card. Its pointer events reach the
    /// controller with [`Source::Downloads`].
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        parent: &NSView,
    ) -> Self {
        let root = Surface::new(mtm, Fill::Clear, 0.0);
        root.set_clips(true);
        parent.addSubview(&root);
        let folder = label(mtm, "Open folder", text::CAPTION, Face::Ui, Color::Ink2);
        folder.setToolTip(Some(&NSString::from_str("Show Downloads in Finder")));
        root.addSubview(&folder);
        let clear = label(mtm, "Clear", text::CAPTION, Face::Ui, Color::Ink2);
        clear.setAlignment(NSTextAlignment::Right);
        clear.setToolTip(Some(&NSString::from_str("Clear finished downloads")));
        root.addSubview(&clear);
        let list = Surface::new(mtm, Fill::Clear, 0.0);
        list.set_clips(true);
        root.addSubview(&list);
        // An empty state, so the serif.
        let empty = label(
            mtm,
            "No downloads yet",
            text::BODY,
            Face::Display,
            Color::Ink3,
        );
        center_text(&empty);
        list.addSubview(&empty);
        // Over everything: takes the pointer for the rows and the links.
        let events = EventView::new(mtm, Source::Downloads, true, false);
        events.set_handler(handler(controller));
        events.track_pointer();
        events.setAutoresizingMask(fill_mask());
        root.addSubview(&events);
        Self {
            root,
            folder,
            clear,
            list,
            empty,
            rows: HashMap::new(),
            hover: Cell::new(None),
            size: Cell::new((0.0, 0.0)),
        }
    }

    /// Creates and removes rows and sets every text. No frames.
    pub(super) fn sync(&mut self, mtm: MainThreadMarker, downloads: &Downloads) {
        self.rows.retain(|id, row| {
            let keep = downloads.get(*id).is_some();
            if !keep {
                row.remove();
            }
            keep
        });
        let now = SystemTime::now();
        for download in downloads.all() {
            let list = &self.list;
            self.rows
                .entry(download.id)
                .or_insert_with(|| RowViews::new(mtm, list))
                .update(mtm, download, now);
        }
        self.clear.setHidden(!downloads.has_finished());
        self.empty.setHidden(!downloads.is_empty());
        self.update_hover();
    }

    /// The size last laid out.
    pub(super) fn size(&self) -> (f64, f64) {
        self.size.get()
    }

    /// The layout at the size last laid out.
    pub(super) fn current(&self, downloads: &Downloads, scroll: f64) -> DownloadsLayout {
        let (w, h) = self.size.get();
        downloads_layout(downloads, w, h, scroll)
    }

    /// Frames the list at `width` by `height` and everything inside it.
    pub(super) fn layout_inside(
        &self,
        downloads: &Downloads,
        (width, height): (f64, f64),
        scroll: f64,
    ) {
        self.size.set((width, height));
        self.root
            .setFrame(ns_rect(Rect::new(0.0, 0.0, width, height)));
        let layout = downloads_layout(downloads, width, height, scroll);
        place_link(&self.folder, layout.folder);
        if let Some(clear) = layout.clear {
            place_link(&self.clear, clear);
        }
        self.list.setFrame(ns_rect(layout.list));
        place_label(
            &self.empty,
            0.0,
            layout.list.width,
            layout.list.height.min(160.0),
        );
        for row in &layout.rows {
            if let Some(views) = self.rows.get(&row.id) {
                views.place(row);
            }
        }
    }

    /// Tracks the pointer over the list. Returns what a press landed on.
    pub(super) fn pointer(
        &self,
        kind: Pointer,
        x: f64,
        y: f64,
        layout: &DownloadsLayout,
    ) -> Option<DownloadsHit> {
        let hit = match kind {
            Pointer::Exited => None,
            _ => layout.hit(x, y),
        };
        if self.hover.replace(hit) != hit {
            self.update_hover();
        }
        (kind == Pointer::Down).then_some(hit).flatten()
    }

    /// Hover fills, the button in the slot of the row under the pointer, and
    /// the links' emphasis.
    fn update_hover(&self) {
        let hover = self.hover.get();
        let lit = hover.and_then(DownloadsHit::download);
        for (id, row) in &self.rows {
            let on_button = matches!(hover, Some(DownloadsHit::Action(h, _)) if h == *id);
            row.light(lit == Some(*id), on_button);
        }
        for (view, hit) in [
            (&self.folder, DownloadsHit::Folder),
            (&self.clear, DownloadsHit::Clear),
        ] {
            let tint = if hover == Some(hit) {
                Color::Ink
            } else {
                Color::Ink2
            };
            view.setTextColor(Some(&color(tint)));
        }
    }
}

/// Frames a one-line link in `rect`, its text inset as a row's.
fn place_link(view: &NSTextField, rect: Rect) {
    let line = text::CAPTION.line;
    view.setFrame(ns_rect(Rect::new(
        rect.x + space::S8,
        rect.y + (rect.height - line) / 2.0,
        // Ends where the rows' ages end.
        (rect.width - space::S8 - space::S4).max(0.0),
        line,
    )));
}
