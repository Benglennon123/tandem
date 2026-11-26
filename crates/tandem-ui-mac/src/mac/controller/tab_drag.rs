//! Dragging a tab row: reorder, pin or unpin, or move it to another space.
//!
//! The row follows the pointer and a thin ink line shows where it will land.
//! Nothing moves in the model until the row is let go, so the other rows stay
//! still while you aim. Over a space dot, the line gives way to that dot, and
//! letting go moves the tab to that space. Outside the window, the tab moves to
//! another window, see `multi`.

use super::*;

/// Pointer travel before a press on a tab becomes a drag, in points.
pub(super) const DRAG_SLOP: f64 = 4.0;

/// A press on a tab that may become a drag.
#[derive(Debug, Clone, Copy)]
pub(super) struct Drag {
    pub(super) item: SidebarItem,
    pub(super) start: (f64, f64),
    pub(super) grab: (f64, f64),
    pub(super) active: bool,
    /// Where the tab lands in this space if let go now.
    pub(super) target: Option<layout::DropTarget>,
    /// The space dot under the pointer, by index, if it is another space.
    pub(super) space: Option<usize>,
}

impl Drag {
    /// A press on `item`, at `rect`, that has not moved yet.
    pub(super) fn new(item: SidebarItem, rect: Rect, x: f64, y: f64) -> Self {
        Self {
            item,
            start: (x, y),
            grab: (x - rect.x, y - rect.y),
            active: false,
            target: None,
            space: None,
        }
    }
}

impl State {
    /// The pointer moved with a tab pressed.
    pub(super) fn drag_moved(&mut self, layout: &layout::SpaceLayout, x: f64, y: f64) -> bool {
        let Some(mut drag) = self.drag else {
            return false;
        };
        let (dx, dy) = (x - drag.start.0, y - drag.start.1);
        if !drag.active && dx.hypot(dy) >= DRAG_SLOP {
            drag.active = true;
            // Lift the dragged row above its neighbours.
            if let Some(row) = self.active_row(drag.item) {
                let page = self.active_page_view();
                row.root.removeFromSuperview();
                if let Some(page) = page {
                    page.addSubview(&row.root);
                }
            }
        }
        if !drag.active {
            self.drag = Some(drag);
            return true;
        }
        let (Some(rect), Some(tab)) = (layout.rect_of(drag.item), drag.item.tab()) else {
            self.drag = Some(drag);
            return true;
        };
        let frame = Rect::new(rect.x, y - drag.grab.1, rect.width, rect.height);
        if let Some(row) = self.active_row(drag.item) {
            row.root.setFrame(ns_rect(frame));
        }
        drag.space = self.space_dot_at(x, y);
        drag.target = if drag.space.is_some() {
            None
        } else {
            // Aim with the row's centre, not the pointer, so a drag feels the same
            // wherever the row was grabbed.
            let from = self.browser.active_space().position(tab);
            let agent = self.browser.tab(tab).is_some_and(|t| t.agent.is_some());
            layout.drop_target(frame.center().1, agent, from)
        };
        self.drag = Some(drag);
        self.show_drop(&drag);
        true
    }

    /// The button came up. Applies the drop, if the pointer moved far enough to drag.
    pub(super) fn drag_ended(&mut self) {
        let Some(drag) = self.drag.take().filter(|d| d.active) else {
            return;
        };
        self.ui.drop_line.setHidden(true);
        let Some(tab) = drag.item.tab() else { return };
        if self.drag_released(tab) {
            // Left the window: the coordinator moves it to another one.
        } else if let Some(space) = drag.space.and_then(|i| self.browser.spaces().get(i)) {
            let id = space.id();
            if self.browser.move_to_space(tab, id).is_ok() {
                tracing::info!(%tab, space = %space_name(&self.browser, id), "tab dropped on a space");
            }
        } else if let Some(target) = drag.target {
            let _ = self.browser.move_to(tab, target.section, target.index);
        }
        self.render(ROWS_DURATION);
    }

    /// Index of the space dot under a sidebar point, unless it is the active space.
    fn space_dot_at(&self, x: f64, y: f64) -> Option<usize> {
        let (width, height) = self.sidebar_size();
        let dots = layout::space_dots(width, height, self.browser.spaces().len());
        dots.iter()
            .position(|r| r.contains(x, y))
            .filter(|i| *i != self.browser.active_space_index())
    }

    /// Shows where the drag lands: the insertion line, or the space dot it is over.
    fn show_drop(&self, drag: &Drag) {
        match drag.target {
            Some(target) => {
                self.ui.drop_line.setFrame(ns_rect(target.line));
                self.ui.drop_line.setHidden(false);
            }
            None => self.ui.drop_line.setHidden(true),
        }
        let active = self.browser.active_space_index();
        for (i, dot) in self.ui.dots.iter().enumerate() {
            dot.set_fill(Fill::Dot {
                active: i == active || Some(i) == drag.space,
            });
        }
    }
}

/// A space's name, for logs.
fn space_name(browser: &Browser, id: SpaceId) -> String {
    browser
        .space(id)
        .map(|s| s.name().to_owned())
        .unwrap_or_default()
}
