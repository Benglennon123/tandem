//! Pointer, drag and swipe input on the sidebar.

use super::*;

/// Pointer travel before a press on a tab becomes a drag, in points.
pub(super) const DRAG_SLOP: f64 = 4.0;
/// Fraction of the sidebar width a swipe must travel to switch spaces.
pub(super) const SWIPE_FRACTION: f64 = 0.22;
/// How much a swipe past the first or last space moves, as a fraction of the finger travel.
pub(super) const RUBBER_BAND: f64 = 0.25;

/// A press on a tab that may become a drag.
#[derive(Debug, Clone, Copy)]
pub(super) struct Drag {
    pub(super) item: SidebarItem,
    pub(super) start: (f64, f64),
    pub(super) grab: (f64, f64),
    pub(super) active: bool,
}

impl State {
    pub(super) fn sidebar_size(&self) -> (f64, f64) {
        let size = self.ui.sidebar.bounds().size;
        (size.width, size.height)
    }

    pub(super) fn sidebar_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let (width, height) = self.sidebar_size();
        if y < SPACE_TOP {
            let hit = self.sidebar_chrome().hit(x, y);
            if self.hover.take().is_some() {
                self.update_fills();
            }
            if hit != self.chrome_hover && matches!(kind, Pointer::Moved | Pointer::Exited) {
                self.chrome_hover = if kind == Pointer::Exited { None } else { hit };
                self.update_toolbar();
            }
            return match (kind, hit) {
                (Pointer::Down, Some(hit)) => {
                    self.chrome_click(hit);
                    true
                }
                (Pointer::Down, None) => false,
                _ => true,
            };
        }
        if self.chrome_hover.take().is_some() {
            self.update_toolbar();
        }
        let layout = layout::layout_space(self.browser.active_space(), width);
        match kind {
            Pointer::Moved => {
                let hit = if y < height - BOTTOM_BAR_HEIGHT {
                    layout.hit(x, y)
                } else {
                    None
                };
                if hit != self.hover {
                    self.hover = hit;
                    self.update_fills();
                }
                true
            }
            Pointer::Exited => {
                if self.hover.take().is_some() {
                    self.update_fills();
                }
                if self.chrome_hover.take().is_some() {
                    self.update_toolbar();
                }
                true
            }
            Pointer::Down => {
                if y >= height - BOTTOM_BAR_HEIGHT {
                    let dots = layout::space_dots(width, height, self.browser.spaces().len());
                    return match dots.iter().position(|r| r.contains(x, y)) {
                        Some(i) => {
                            self.browser.switch_space(i);
                            self.render(SPACE_DURATION);
                            true
                        }
                        None => false,
                    };
                }
                if let Some(tab) = self.speaker_hit(&layout, x, y) {
                    self.toggle_mute(tab);
                    self.render(0.0);
                    return true;
                }
                match layout.hit(x, y) {
                    Some(SidebarHit::Close(tab)) => {
                        self.close_tab(tab);
                        self.render(ROWS_DURATION);
                        true
                    }
                    Some(SidebarHit::Item(SidebarItem::NewTab)) => {
                        self.command.open(CommandMode::NewTab, &self.browser);
                        self.render(0.0);
                        true
                    }
                    Some(SidebarHit::Item(SidebarItem::Header(section))) => {
                        self.browser.toggle_collapsed(section);
                        self.render(ROWS_DURATION);
                        true
                    }
                    Some(SidebarHit::Item(item)) => {
                        if let (Some(tab), Some(rect)) = (item.tab(), layout.rect_of(item)) {
                            let _ = self.browser.activate(tab);
                            self.drag = Some(Drag {
                                item,
                                start: (x, y),
                                grab: (x - rect.x, y - rect.y),
                                active: false,
                            });
                            self.render(0.0);
                        }
                        true
                    }
                    None => false,
                }
            }
            Pointer::Dragged => {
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
                self.drag = Some(drag);
                if !drag.active {
                    return true;
                }
                if let (Some(rect), Some(tab)) = (layout.rect_of(drag.item), drag.item.tab()) {
                    let frame = Rect::new(rect.x, y - drag.grab.1, rect.width, rect.height);
                    if let Some(row) = self.active_row(drag.item) {
                        row.root.setFrame(ns_rect(frame));
                    }
                    // Aim with the row's centre, not the pointer, so a drag feels the same
                    // wherever the row was grabbed.
                    let current = self.browser.active_space().position(tab);
                    let agent = self.browser.tab(tab).is_some_and(|t| t.agent.is_some());
                    let target = layout.drop_target(frame.center().1, agent);
                    if let Some((section, index)) = target
                        && target != current
                    {
                        let _ = self.browser.move_to(tab, section, index);
                        self.render(ROWS_DURATION);
                    }
                }
                true
            }
            Pointer::Up => {
                if let Some(drag) = self.drag.take().filter(|d| d.active) {
                    self.drag_released(drag.item.tab());
                    self.render(ROWS_DURATION);
                }
                true
            }
        }
    }

    pub(super) fn sidebar_swipe(&mut self, dx: f64, dy: f64, phase: ScrollPhase) -> bool {
        match phase {
            ScrollPhase::Began => {
                self.swipe = Some(0.0);
                true
            }
            ScrollPhase::Changed => {
                let Some(total) = self.swipe else {
                    return false;
                };
                if total == 0.0 && dy.abs() > dx.abs() {
                    // Vertical scroll, not a space swipe.
                    self.swipe = None;
                    return false;
                }
                self.swipe = Some(total + dx);
                self.render(0.0);
                true
            }
            ScrollPhase::Ended | ScrollPhase::Cancelled => {
                let Some(total) = self.swipe.take() else {
                    return false;
                };
                let threshold = (self.sidebar.width() * SWIPE_FRACTION).max(40.0);
                if phase == ScrollPhase::Ended {
                    if total <= -threshold {
                        self.browser.cycle_space(true);
                    } else if total >= threshold {
                        self.browser.cycle_space(false);
                    }
                }
                self.render(SPACE_DURATION);
                true
            }
            ScrollPhase::Other => false,
        }
    }

    /// The swipe offset to draw, with resistance past the first and last space.
    pub(super) fn swipe_offset(&self) -> f64 {
        let Some(total) = self.swipe else { return 0.0 };
        let index = self.browser.active_space_index();
        let last = self.browser.spaces().len() - 1;
        if (index == 0 && total > 0.0) || (index == last && total < 0.0) {
            total * RUBBER_BAND
        } else {
            total
        }
    }
}
