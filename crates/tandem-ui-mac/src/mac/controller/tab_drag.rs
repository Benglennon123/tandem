//! Dragging a tab row: reorder, pin or unpin, or move it to another space.
//!
//! The row follows the pointer and a thin ink line shows where it will land.
//! Nothing moves in the model until the row is let go, so the other rows stay
//! still while you aim. Over a space dot, the line gives way to that dot, and
//! letting go moves the tab to that space. Outside the window, the tab moves to
//! another window, see `multi`.
//!
//! Over the Essentials grid an upright line shows the slot a row joins. A tile
//! follows the pointer both ways: within the grid it reorders, dropped among the
//! rows it leaves the grid. A folder header drags its whole folder between the
//! top level entries of the Pinned section and the tab list, pinning or
//! unpinning its tabs when it crosses. A press on a folder that never becomes a
//! drag folds it.
//!
//! A row pulled off its split's block ends the split when let go, and lands
//! where the line shows. The block hides meanwhile. Within the block it stays.
//!
//! Past the sidebar a tab leaves the list and comes with the pointer as a card.
//! Near a side of the page it opens in split view, see `split_drag`. Nothing in
//! the list is aimed at from there. Escape ends any drag with nothing changed.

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
    /// The row is off its split's block, so letting go ends the split.
    pub(super) pulled_out: bool,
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
            pulled_out: false,
        }
    }
}

/// A lifted view, its parent while lifted, and where page coordinates start in it.
type Lifted = (Retained<Surface>, Retained<NSView>, (f64, f64));

impl State {
    /// The pointer moved with a tab pressed.
    pub(super) fn drag_moved(&mut self, layout: &layout::SpaceLayout, x: f64, y: f64) -> bool {
        let Some(mut drag) = self.drag else {
            return false;
        };
        let (dx, dy) = (x - drag.start.0, y - drag.start.1);
        if !drag.active && dx.hypot(dy) >= DRAG_SLOP {
            drag.active = true;
            // Lift the dragged row or tile above its neighbours.
            if let Some((view, parent, _)) = self.lifted_view(drag.item) {
                view.removeFromSuperview();
                parent.addSubview(&view);
            }
            // Before anything renders, so the row stays in hand.
            self.drag = Some(drag);
            // A row in the hand is solid, and leaves whole paper behind.
            self.ui.glass.close();
            self.apply_sidebar_frames(&self.chrome_now());
            self.update_fills();
            self.split_drag_started();
        }
        if !drag.active {
            self.drag = Some(drag);
            return true;
        }
        let Some(rect) = layout.rect_of(drag.item) else {
            self.drag = Some(drag);
            return true;
        };
        let (wx, wy) = self.page_origin_in_window();
        self.aim_split(drag.item, x + wx, y + wy);
        if self.row_is_out() {
            drag.target = None;
            drag.space = None;
            drag.pulled_out = false;
            self.drag = Some(drag);
            self.show_drop(&drag);
            return true;
        }
        let tile = drag.item.is_tile();
        // A row follows the pointer down the sidebar, or along the strip's
        // row. A tile follows it both ways.
        let across = layout.is_across();
        let left = if tile || across {
            x - drag.grab.0
        } else {
            rect.x
        };
        let top = if across && !tile {
            rect.y
        } else {
            y - drag.grab.1
        };
        let frame = Rect::new(left, top, rect.width, rect.height);
        if let Some((view, _, (ox, oy))) = self.lifted_view(drag.item) {
            view.setFrame(ns_rect(frame.offset(ox, oy)));
        }
        let (cx, cy) = frame.center();
        drag.space = None;
        let block = (drag.item.tab().filter(|_| !tile)).and_then(|t| layout.split_block(t));
        drag.pulled_out = block.is_some_and(|b| !b.contains(cx, cy));
        drag.target = match drag.item {
            SidebarItem::Folder(folder) => {
                let space = self.browser.active_space();
                let members = space.folder(folder).map(|f| f.tabs().to_vec());
                members.and_then(|m| {
                    let from = space.position(*m.first()?)?;
                    layout.folder_drop_target(cx, cy, from, m.len())
                })
            }
            item => {
                drag.space = self.space_dot_at(x, y);
                match item.tab().filter(|_| drag.space.is_none()) {
                    // Aim with the row's centre, not the pointer, so a drag feels the
                    // same wherever the row was grabbed. Across the grid a row aims
                    // with the pointer, a tile with its centre.
                    Some(tab) => {
                        let from = self.browser.position(tab);
                        let agent = self.browser.tab(tab).is_some_and(|t| t.agent.is_some());
                        let x = if tile || across { cx } else { x };
                        match block {
                            // An Essential's row goes, and its tile stays where it is.
                            Some(_) if !drag.pulled_out || self.browser.is_essential(tab) => None,
                            Some(_) => layout.pull_out_target(x, cy, agent, from),
                            None => layout.drop_target(x, cy, agent, from),
                        }
                    }
                    None => None,
                }
            }
        };
        self.drag = Some(drag);
        self.show_drop(&drag);
        self.aim_hold(layout, x, y, &drag);
        true
    }

    /// Hides the held row or tile while a card stands in for it.
    pub(super) fn hide_held(&self, item: SidebarItem, hidden: bool) {
        if let Some((view, ..)) = self.lifted_view(item) {
            view.setHidden(hidden);
        }
    }

    /// The icon the held row or tile shows, if it has one.
    pub(super) fn held_icon(&self, item: SidebarItem) -> Option<Retained<NSImage>> {
        let (icon, _) = match item {
            SidebarItem::Essential(tab) => &self.ui.tiles.get(&tab)?.favicon,
            _ => self.active_row(item)?.favicon.as_ref()?,
        };
        icon.image()
    }

    /// The view a drag moves, the view it sits in while lifted, and where page
    /// coordinates start in that view. A tile stays in the Essentials view. A
    /// row lifts out of its page into the sidebar, so the list's clip under the
    /// grid never hides it. [`State::set_down`] puts it back.
    fn lifted_view(&self, item: SidebarItem) -> Option<Lifted> {
        match item {
            SidebarItem::Essential(tab) => {
                let tile = self.ui.tiles.get(&tab)?;
                let parent = Retained::into_super(self.ui.essentials.clone());
                Some((tile.root.clone(), parent, (0.0, 0.0)))
            }
            _ => {
                let parent = Retained::into_super(self.ui.sidebar.clone());
                Some((
                    self.active_row(item)?.root.clone(),
                    parent,
                    self.page_origin(),
                ))
            }
        }
    }

    /// Puts a lifted row back in the active page, where the next render frames it.
    pub(super) fn set_down(&self, item: SidebarItem) {
        self.hide_held(item, false);
        if item.is_tile() {
            return;
        }
        if let (Some(row), Some(page)) = (self.active_row(item), self.active_page_view()) {
            row.root.removeFromSuperview();
            page.addSubview(&row.root);
        }
    }

    /// The button came up at `x`, `y`. Applies the drop, if the pointer moved far
    /// enough to drag. A press on a folder header that never moved folds the folder.
    pub(super) fn drag_ended(&mut self, x: f64, y: f64) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if drag.active {
            self.set_down(drag.item);
        }
        let held = self.end_hold();
        if let (true, Some(held), Some(tab)) = (drag.active, held, drag.item.tab()) {
            self.ui.drop_line.setHidden(true);
            self.split_drag_ended();
            if drag.pulled_out {
                self.browser.unsplit(tab);
            }
            self.fold_held(held, tab);
            self.render(ROWS_DURATION);
            return;
        }
        if !drag.active {
            self.split_drag_ended();
            if let SidebarItem::Folder(folder) = drag.item {
                self.browser.toggle_folder(folder);
                crate::mac::usage::feature_via(
                    tandem_telemetry::Feature::FolderToggled,
                    tandem_telemetry::Via::Mouse,
                );
                self.render(ROWS_DURATION);
            }
            return;
        }
        self.ui.drop_line.setHidden(true);
        if let (SidebarItem::Folder(folder), Some(target)) = (drag.item, drag.target) {
            self.browser
                .move_folder(folder, target.section, target.index);
            tracing::info!(?folder, index = target.index, "folder moved");
        }
        let Some(tab) = drag.item.tab() else {
            self.split_drag_ended();
            self.render(ROWS_DURATION);
            return;
        };
        let (wx, wy) = self.page_origin_in_window();
        if self.drag_released(tab, x + wx, y + wy) {
            // Left the window: the coordinator moves it to another one.
        } else if self.drop_on_page() {
            // Near a side of the page: it takes the pane that opened.
        } else if let Some(space) = drag.space.and_then(|i| self.browser.spaces().get(i)) {
            let id = space.id();
            if self.browser.move_to_space(tab, id).is_ok() {
                tracing::info!(%tab, space = %space_name(&self.browser, id), "tab dropped on a space");
            }
        } else {
            if drag.pulled_out && self.browser.unsplit(tab) {
                tracing::info!(%tab, "tab pulled out of its split");
            }
            self.land(tab, drag.target);
        }
        self.split_drag_ended();
        self.render(ROWS_DURATION);
    }

    /// Moves `tab` to where the drop line showed, if it did.
    fn land(&mut self, tab: TabId, target: Option<layout::DropTarget>) {
        if let Some(target) = target {
            let moved = match target.section {
                Section::Essentials => self.browser.add_essential(tab, target.index).map(|_| ()),
                section if section.holds_folders() => {
                    self.browser
                        .move_to_folder(tab, section, target.folder, target.index)
                }
                section => self.browser.move_to(tab, section, target.index),
            };
            tracing::debug!(%tab, ?target.section, index = target.index, ok = moved.is_ok(), "tab dropped");
        }
    }

    /// Index of the space dot under a page point, unless it is the active space.
    fn space_dot_at(&self, x: f64, y: f64) -> Option<usize> {
        let (ox, oy) = self.page_origin();
        let (x, y) = (x + ox, y + oy);
        self.dot_targets()
            .iter()
            .position(|r| r.contains(x, y))
            .filter(|i| *i != self.browser.active_space_index())
    }

    /// Shows where the drag lands: the insertion line, or the space dot it is over.
    fn show_drop(&self, drag: &Drag) {
        self.show_split_blocks();
        match drag.target {
            Some(target) => {
                // The line lives in the sidebar, over the pages.
                let (ox, oy) = self.page_origin();
                self.ui
                    .drop_line
                    .setFrame(ns_rect(target.line.offset(ox, oy)));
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

impl ChromeController {
    /// Presses `tab`'s row and drags it to `x`, `y` in the window, through the
    /// sidebar's own events, and holds it there. For the screenshots.
    pub(crate) fn hold_tab_at(&self, tab: TabId, x: f64, y: f64) {
        let found = self.with_state(|s| {
            let item = if s.browser.is_essential(tab) {
                SidebarItem::Essential(tab)
            } else {
                SidebarItem::Tab(tab)
            };
            let (rx, ry) = s.row_in_window(item)?.center();
            let at = s.chrome_now().sidebar;
            let to = (x - at.x, y - at.y);
            Some((s.ui.sidebar.clone(), (rx - at.x, ry - at.y), to))
        });
        let Some((sidebar, from, to)) = found.flatten() else {
            return;
        };
        for (kind, (x, y)) in [
            (Pointer::Down, from),
            (Pointer::Dragged, to),
            (Pointer::Dragged, to),
        ] {
            let clicks = isize::from(kind == Pointer::Down);
            sidebar.send(ViewEvent::Pointer { kind, x, y, clicks });
        }
    }
}
