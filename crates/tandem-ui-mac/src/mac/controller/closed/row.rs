//! The Closed row at the bottom of the tab list: "Closed", how many, and a
//! chevron, like a settled list. It shows while any tab is closed. Pressing it
//! opens the Closed panel over the tab list, and pressing it again closes it.
//! It is your list, so ink, quiet until hovered.

use std::cell::Cell;

use super::super::*;
use crate::model::closed_panel::closed_row;

/// Size of the chevron at the row's right.
const CHEVRON: f64 = 16.0;

/// The row's views.
pub(super) struct ClosedRow {
    host: Retained<EventView>,
    root: Retained<Surface>,
    title: Retained<NSTextField>,
    count: Retained<NSTextField>,
    chevron: Retained<NSImageView>,
    hovered: Cell<bool>,
    open: Cell<bool>,
}

impl ClosedRow {
    /// Builds the hidden row in `parent`. Its pointer events reach the controller
    /// with [`Source::ClosedRow`].
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        parent: &NSView,
    ) -> Self {
        let host = EventView::new(mtm, Source::ClosedRow, true, false);
        host.set_handler(handler(controller));
        host.track_pointer();
        host.setHidden(true);
        parent.addSubview(&host);
        let root = Surface::new(
            mtm,
            Fill::Row {
                selected: false,
                hovered: false,
            },
            radius::ROW,
        );
        root.set_passive(true);
        host.addSubview(&root);
        let style = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let title = label(mtm, "Closed", style, Face::Ui, Color::Ink2);
        root.addSubview(&title);
        // As a folder header's count.
        let count = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
        count.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        root.addSubview(&count);
        let chevron = symbol_view(mtm, "chevron.up", ICON_TINY, Weight::Medium, Color::Ink3);
        root.addSubview(&chevron);
        host.setToolTip(Some(&NSString::from_str("Closed tabs  \u{21e7}\u{2318}Y")));
        Self {
            host,
            root,
            title,
            count,
            chevron,
            hovered: Cell::new(false),
            open: Cell::new(false),
        }
    }

    /// Sets the count and whether the panel is open. `shown` hides the row when
    /// nothing is closed, or the tabs run along the top.
    pub(super) fn sync(&self, shown: bool, count: usize, open: bool) {
        self.host.setHidden(!shown);
        set_text(&self.count, &count.to_string());
        self.count.setHidden(count == 0);
        crate::mac::access::apply(
            &self.root,
            &crate::model::access::sidebar::closed_row(count, open),
            crate::mac::views::PressAt::Middle,
        );
        // The list unfolds upward, so the chevron points up, then down to fold it.
        if self.open.replace(open) != open {
            let name = if open { "chevron.down" } else { "chevron.up" };
            self.chevron
                .setImage(symbol(name, ICON_TINY, Weight::Medium).as_deref());
        }
        self.update_fill();
    }

    /// Frames the row at `rect`, in its parent's coordinates.
    pub(super) fn place(&self, rect: Rect) {
        self.host.setFrame(ns_rect(rect));
        let (w, h) = (rect.width, rect.height);
        self.root.setFrame(ns_rect(Rect::new(0.0, 0.0, w, h)));
        let pad = space::S8;
        let chevron_x = w - pad - CHEVRON;
        self.chevron.setFrame(ns_rect(Rect::new(
            chevron_x,
            (h - CHEVRON) / 2.0,
            CHEVRON,
            CHEVRON,
        )));
        let count_w = 48.0;
        let count_x = chevron_x - space::S4 - count_w;
        place_label(&self.count, count_x, count_w, h);
        place_label(&self.title, pad, (count_x - pad).max(0.0), h);
    }

    /// Lights the row under the pointer. Returns true on a press.
    pub(super) fn pointer(&self, kind: Pointer) -> bool {
        let hovered = match kind {
            Pointer::Moved | Pointer::Down => true,
            Pointer::Exited => false,
            _ => return false,
        };
        if self.hovered.replace(hovered) != hovered {
            self.update_fill();
        }
        kind == Pointer::Down
    }

    fn update_fill(&self) {
        let lit = self.hovered.get() || self.open.get();
        self.root.set_fill(Fill::Row {
            selected: false,
            hovered: lit,
        });
        self.title
            .setTextColor(Some(&color(if lit { Color::Ink } else { Color::Ink2 })));
    }
}

impl State {
    /// A pointer event on the Closed row.
    pub(in super::super) fn closed_row_pointer(&mut self, kind: Pointer) -> bool {
        if self.closed.row.pointer(kind) {
            self.toggle_closed_panel();
        }
        true
    }

    /// Frames the Closed row with its bottom at `bottom`, in sidebar
    /// coordinates. Returns the height it takes from the tab list.
    /// The room the Closed row takes above `bottom`, without placing it.
    pub(in super::super) fn closed_row_room(&self, width: f64, bottom: f64) -> f64 {
        let open = self.closed.model.is_open();
        closed_row(width, bottom, self.closed.total, open).map_or(0.0, |r| r.height + space::S4)
    }

    pub(in super::super) fn apply_closed_row_frames(&self, width: f64, bottom: f64) -> f64 {
        let open = self.closed.model.is_open();
        match closed_row(width, bottom, self.closed.total, open) {
            Some(rect) => {
                self.closed.row.place(rect);
                rect.height + space::S4
            }
            None => 0.0,
        }
    }
}
