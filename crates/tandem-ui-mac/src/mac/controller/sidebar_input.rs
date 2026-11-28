//! Pointer and swipe input on the sidebar. Dragging a tab lives in `tab_drag`.

use super::*;

/// Fraction of the sidebar width a swipe must travel to switch spaces.
pub(super) const SWIPE_FRACTION: f64 = 0.22;
/// How much a swipe past the first or last space moves, as a fraction of the finger travel.
pub(super) const RUBBER_BAND: f64 = 0.25;

impl State {
    pub(super) fn sidebar_size(&self) -> (f64, f64) {
        let size = self.ui.sidebar.bounds().size;
        (size.width, size.height)
    }

    pub(super) fn sidebar_pointer(&mut self, kind: Pointer, x: f64, y: f64, clicks: isize) -> bool {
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
        let layout = layout::layout_space(
            self.browser.active_space(),
            self.browser.essentials(),
            |t| self.browser.agent_name(t),
            width,
        );
        match kind {
            Pointer::Moved => {
                let on_plus = layout::new_space_button(width, height).contains(x, y);
                self.ui.new_space.set_fill(Fill::Tool { hovered: on_plus });
                let on_gear = layout::settings_button(height).contains(x, y);
                self.ui.settings.set_fill(Fill::Tool {
                    hovered: on_gear || self.cover_in_page(),
                });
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
                self.ui.new_space.set_fill(Fill::Tool { hovered: false });
                self.ui.settings.set_fill(Fill::Tool {
                    hovered: self.cover_in_page(),
                });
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
                    if layout::settings_button(height).contains(x, y) {
                        self.deferred.push(Command::OpenSettings);
                        return true;
                    }
                    if layout::new_space_button(width, height).contains(x, y) {
                        // The name sheet needs the state free, so it runs after this event.
                        self.deferred.push(Command::NewSpace);
                        return true;
                    }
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
                if clicks >= 2 && layout.header.contains(x, y) {
                    // The name sheet needs the state free, so it runs after this event.
                    self.deferred.push(Command::RenameSpace);
                    return true;
                }
                if let Some(tab) = self.speaker_hit(&layout, x, y) {
                    self.toggle_mute(tab);
                    self.render(0.0);
                    return true;
                }
                if let Some(tab) = self
                    .marker_hit(&layout, x, y)
                    .or_else(|| self.tile_marker_hit(&layout, x, y))
                {
                    self.back_to_pinned(tab);
                    self.render(0.0);
                    return true;
                }
                match layout.hit(x, y) {
                    Some(SidebarHit::Clear(_)) => {
                        let tabs = self.browser.clearable_tabs();
                        tracing::info!(count = tabs.len(), "tabs cleared");
                        self.close_many(&tabs);
                        self.render(ROWS_DURATION);
                        true
                    }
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
                    // The hairline does nothing on click. Only its "Clear" acts.
                    Some(SidebarHit::Item(SidebarItem::Header(_))) => true,
                    Some(SidebarHit::Item(item @ SidebarItem::Folder(_))) => {
                        // Folds on release, unless the press becomes a drag.
                        if let Some(rect) = layout.rect_of(item) {
                            self.drag = Some(Drag::new(item, rect, x, y));
                        }
                        true
                    }
                    Some(SidebarHit::Item(item)) => {
                        if let (Some(tab), Some(rect)) = (item.tab(), layout.rect_of(item)) {
                            let _ = self.browser.activate(tab);
                            self.drag = Some(Drag::new(item, rect, x, y));
                            self.render(0.0);
                        }
                        true
                    }
                    None => false,
                }
            }
            Pointer::Dragged => self.drag_moved(&layout, x, y),
            Pointer::Up => {
                self.drag_ended();
                true
            }
            Pointer::Secondary => match layout.hit(x, y) {
                Some(
                    SidebarHit::Item(SidebarItem::Tab(tab) | SidebarItem::Essential(tab))
                    | SidebarHit::Close(tab),
                ) => {
                    self.request_tab_menu(tab, x, y);
                    true
                }
                Some(SidebarHit::Item(SidebarItem::Folder(folder))) => {
                    self.request_menu(tab_menu::MenuTarget::Folder(folder), x, y);
                    true
                }
                _ if layout.header.contains(x, y) => {
                    let space = self.browser.active_space().id();
                    self.request_menu(tab_menu::MenuTarget::Space(space), x, y);
                    true
                }
                _ => false,
            },
            Pointer::Middle => match layout.hit(x, y) {
                Some(
                    SidebarHit::Item(SidebarItem::Tab(tab) | SidebarItem::Essential(tab))
                    | SidebarHit::Close(tab),
                ) => {
                    self.close_tab(tab);
                    self.render(ROWS_DURATION);
                    true
                }
                _ => false,
            },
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
