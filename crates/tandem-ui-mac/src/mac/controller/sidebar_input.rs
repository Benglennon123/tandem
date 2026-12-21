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
        if self.on_top() {
            return self.strip_pointer(kind, x, y);
        }
        let (width, _) = self.sidebar_size();
        let layout = self.space_layout(self.browser.active_space(), width, None);
        // A drag keeps going wherever the pointer goes.
        if self.drag.is_some() && matches!(kind, Pointer::Dragged | Pointer::Up) {
            return self.page_pointer(kind, &layout, x, y, true);
        }
        if y < SPACE_TOP {
            let hit = self.sidebar_chrome().hit(x, y);
            if self.hover.take().is_some() {
                self.update_fills();
            }
            return self.chrome_pointer(kind, hit);
        }
        self.leave_chrome();
        let foot = self.foot();
        let (plus, gear, agents, downloads) =
            (foot.new_space, foot.settings, foot.agents, foot.downloads);
        self.bar_hover(kind, plus.contains(x, y), gear.contains(x, y));
        self.downloads_hover(kind, downloads.contains(x, y));
        self.agents_hover(kind, agents.contains(x, y));
        let on_account = foot.account.is_some_and(|r| r.contains(x, y));
        self.account_hover(kind, on_account);
        let on_update = foot.update.is_some_and(|r| r.contains(x, y));
        self.update_hover(kind, on_update);
        let in_bar = foot.contains(y);
        if in_bar && kind == Pointer::Down && clicks >= 2 && self.space_name_hit(x, y) {
            // The name sheet needs the state free, so it runs after this event.
            self.deferred
                .push((Command::RenameSpace, tandem_telemetry::Via::Mouse));
            return true;
        }
        if in_bar && kind == Pointer::Down {
            if downloads.contains(x, y) {
                let duration = self.show_downloads();
                self.render(duration);
                return true;
            }
            if on_update {
                // Runs on the next turn of the run loop, after this event.
                crate::mac::updater::restart_to_update();
                return true;
            }
            if on_account {
                // Sign-in and settings need the state free, so they run after this event.
                if let Some(command) = Self::account_command() {
                    self.deferred.push((command, tandem_telemetry::Via::Mouse));
                }
                return true;
            }
            if agents.contains(x, y) {
                // The page needs the state free, so it opens after this event.
                self.deferred
                    .push((Command::OpenAgents, tandem_telemetry::Via::Mouse));
                return true;
            }
            return self
                .bar_press(x, y, gear, plus, &foot.dots)
                .unwrap_or(false);
        }
        self.page_pointer(kind, &layout, x, y, !in_bar)
    }

    /// A pointer event over the toolbar or address bar, which `hit` names.
    pub(super) fn chrome_pointer(&mut self, kind: Pointer, hit: Option<ChromeHit>) -> bool {
        if hit != self.chrome_hover && matches!(kind, Pointer::Moved | Pointer::Exited) {
            self.chrome_hover = if kind == Pointer::Exited { None } else { hit };
            self.update_toolbar();
        }
        match (kind, hit) {
            (Pointer::Down, Some(hit)) => {
                self.chrome_click(hit);
                true
            }
            (Pointer::Down, None) => false,
            _ => true,
        }
    }

    /// The pointer left the toolbar.
    pub(super) fn leave_chrome(&mut self) {
        if self.chrome_hover.take().is_some() {
            self.update_toolbar();
        }
    }

    /// Lights the new space and settings buttons under the pointer.
    pub(super) fn bar_hover(&mut self, kind: Pointer, on_plus: bool, on_gear: bool) {
        let (plus, gear) = match kind {
            Pointer::Moved => (on_plus, on_gear),
            Pointer::Exited => (false, false),
            _ => return,
        };
        self.ui.new_space.set_fill(Fill::Tool { hovered: plus });
        // The gear stays lit while settings show in the page.
        self.ui.settings.set_fill(Fill::Tool {
            hovered: gear || self.settings_in_page(),
        });
    }

    /// Lights the agents button under the pointer. It stays lit while the agents
    /// page shows.
    fn agents_hover(&mut self, kind: Pointer, on_agents: bool) {
        let on = match kind {
            Pointer::Moved => on_agents,
            Pointer::Exited => false,
            _ => return,
        };
        self.ui.agents.set_fill(Fill::Tool {
            hovered: on || self.agents_in_page(),
        });
    }

    /// A press on the bar: settings, new space or a space dot. `None` when it
    /// missed them all.
    pub(super) fn bar_press(
        &mut self,
        x: f64,
        y: f64,
        settings: Rect,
        new_space: Rect,
        dots: &[Rect],
    ) -> Option<bool> {
        // The sheets these open need the state free, so they run after this event.
        if settings.contains(x, y) {
            self.deferred
                .push((Command::OpenSettings, tandem_telemetry::Via::Mouse));
            return Some(true);
        }
        if new_space.contains(x, y) {
            self.deferred
                .push((Command::NewSpace, tandem_telemetry::Via::Mouse));
            return Some(true);
        }
        let i = dots.iter().position(|r| r.contains(x, y))?;
        self.browser.switch_space(i);
        crate::mac::usage::feature_via(
            tandem_telemetry::Feature::SpaceSwitched,
            tandem_telemetry::Via::Mouse,
        );
        self.render(SPACE_DURATION);
        Some(true)
    }

    /// A pointer event on a space's page, at `x`, `y` in page coordinates.
    /// `inside` is false when the point is over the bar rather than the page.
    pub(super) fn page_pointer(
        &mut self,
        kind: Pointer,
        layout: &layout::SpaceLayout,
        x: f64,
        y: f64,
        inside: bool,
    ) -> bool {
        let (ox, oy) = self.page_origin();
        match kind {
            Pointer::Moved => {
                let hit = if inside { layout.hit(x, y) } else { None };
                if hit != self.hover {
                    self.hover = hit;
                    self.update_fills();
                    self.aim_tab_ahead(hit);
                }
                true
            }
            Pointer::Exited => {
                if self.hover.take().is_some() {
                    self.update_fills();
                    self.aim_tab_ahead(None);
                }
                self.leave_chrome();
                true
            }
            Pointer::Down if !inside => false,
            Pointer::Down => {
                if let Some(tab) = self.speaker_hit(layout, x, y) {
                    self.toggle_mute(tab);
                    self.render(0.0);
                    return true;
                }
                if let Some(tab) = self
                    .marker_hit(layout, x, y)
                    .or_else(|| self.tile_marker_hit(layout, x, y))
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
                        self.open_command(CommandMode::NewTab);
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
                            self.note_sidebar_open(item, tab);
                            self.split_drag_pressed();
                            let _ = self.browser.activate(tab);
                            self.drag = Some(Drag::new(item, rect, x, y));
                            self.render(0.0);
                        }
                        true
                    }
                    None => false,
                }
            }
            Pointer::Dragged => self.drag_moved(layout, x, y),
            Pointer::Up => {
                self.drag_ended(x, y);
                true
            }
            // Menus open at the point in sidebar coordinates.
            Pointer::Secondary => match layout.hit(x, y).filter(|_| inside) {
                Some(
                    SidebarHit::Item(SidebarItem::Tab(tab) | SidebarItem::Essential(tab))
                    | SidebarHit::Close(tab),
                ) => {
                    self.request_tab_menu(tab, x + ox, y + oy);
                    true
                }
                Some(SidebarHit::Item(SidebarItem::Folder(folder))) => {
                    self.request_menu(tab_menu::MenuTarget::Folder(folder), x + ox, y + oy);
                    true
                }
                _ if self.space_name_hit(x, y) => {
                    let space = self.browser.active_space().id();
                    self.request_menu(tab_menu::MenuTarget::Space(space), x + ox, y + oy);
                    true
                }
                _ => false,
            },
            Pointer::Middle => match layout.hit(x, y).filter(|_| inside) {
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
                    // A vertical gesture scrolls the tab list.
                    return self.scroll_list(dy);
                };
                if total == 0.0 && dy.abs() > dx.abs() {
                    // Vertical scroll, not a space swipe.
                    self.swipe = None;
                    return self.scroll_list(dy);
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
                if phase == ScrollPhase::Ended && total.abs() >= threshold {
                    self.browser.cycle_space(total < 0.0);
                    crate::mac::usage::feature_via(
                        tandem_telemetry::Feature::SpaceSwitched,
                        tandem_telemetry::Via::Swipe,
                    );
                }
                self.render(SPACE_DURATION);
                true
            }
            // Momentum and mouse wheels scroll the list when they run up or down.
            ScrollPhase::Other => dy.abs() > dx.abs() && self.scroll_list(dy),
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

impl State {
    /// Records what kind of sidebar item the human clicked to open.
    fn note_sidebar_open(&self, item: SidebarItem, tab: TabId) {
        let feature = match item {
            SidebarItem::Essential(_) => tandem_telemetry::Feature::EssentialOpened,
            _ if self
                .browser
                .tab(tab)
                .is_some_and(|t| t.pinned_url.is_some()) =>
            {
                tandem_telemetry::Feature::PinnedOpened
            }
            _ => tandem_telemetry::Feature::TabSelected,
        };
        crate::mac::usage::feature_via(feature, tandem_telemetry::Via::Mouse);
    }
}
