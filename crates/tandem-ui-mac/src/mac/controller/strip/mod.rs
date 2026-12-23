//! The tab strip: the sidebar laid across the top of the window, for the `Top`
//! sidebar setting. The geometry is `model::layout::strip`.
//!
//! The strip reuses the sidebar's pages, rows, tiles, agent rows, toolbar and
//! address bar. Only their frames change, and a point in the tab row is moved
//! into page coordinates before the shared page code sees it. What the strip
//! does its own way has its own views, in `views`: the space button, which
//! takes the place of the space name, dots and "+", and the downloads and
//! settings buttons at the toolbar row's end. The Downloads list hangs in a
//! card under the downloads button and opens from it. `input` routes the
//! pointer, and `scroll` moves your tabs along a crowded row.

mod input;
mod scroll;
mod views;

use super::*;
use crate::model::Space;
use crate::model::layout::{SpaceLayout, StripBar};

pub(super) use self::views::{StripViews, build_strip};

impl State {
    /// True when the sidebar is the tab strip across the top.
    pub(super) fn on_top(&self) -> bool {
        self.sidebar.side().is_top()
    }

    /// The window's chrome layout right now.
    pub(super) fn chrome_now(&self) -> ChromeLayout {
        let bounds = self.ui.root.bounds().size;
        self.docked(layout::chrome_layout(
            bounds.width,
            bounds.height,
            &self.sidebar,
            self.window_fullscreen(),
        ))
    }

    /// Right edge and vertical centre of the traffic lights where they rest in
    /// the strip. `None` in fullscreen, where macOS hides them.
    fn strip_lights(&self) -> Option<(f64, f64)> {
        if self.window_fullscreen() {
            return None;
        }
        let zoom = self
            .ui
            .window
            .standardWindowButton(NSWindowButton::ZoomButton)?;
        // SAFETY: reading the view hierarchy on the main thread.
        let parent = unsafe { zoom.superview() }?;
        let r = self
            .ui
            .root
            .convertRect_fromView(zoom.frame(), Some(&parent));
        // The strip rests at the window's top left, so its coordinates are the
        // root's. Mid slide the lights may sit above it, and the model clamps
        // the centre back into the tab row.
        Some((r.origin.x + r.size.width, r.origin.y + r.size.height / 2.0))
    }

    /// The strip's fixed parts for the window as it is.
    pub(super) fn strip_bar(&self) -> StripBar {
        let width = self.ui.root.bounds().size.width;
        let downloads = !self.downloads.model().is_empty();
        let panels = crate::model::web_panel::layout::strip_width(self.panel_count());
        layout::strip_bar(
            width,
            layout::StripParts {
                lights: self.strip_lights(),
                space: self.ui.strip.words.get(),
                panels,
                update: crate::model::update::ready().is_some(),
                downloads,
                account: crate::model::account::on(),
            },
        )
    }

    /// The toolbar and address bar for a chrome layout, in the sidebar or the strip.
    pub(super) fn chrome_for(&self, chrome: &ChromeLayout) -> SidebarChrome {
        if self.on_top() {
            return self.strip_bar().chrome;
        }
        layout::sidebar_chrome(chrome.sidebar.width, self.traffic_lights(chrome))
    }

    /// One space's layout: down a sidebar `width` wide, or across the strip's
    /// tab row as `bar` lays it out.
    pub(super) fn space_layout(
        &self,
        space: &Space,
        width: f64,
        bar: Option<&StripBar>,
    ) -> SpaceLayout {
        match bar {
            Some(bar) => self.strip_row(space, bar),
            None => layout::layout_space(space, self.browser.essentials(), width),
        }
        .scrolled(self.list_scroll.of(space.id()))
    }

    /// The strip's bar when on top, for [`State::space_layout`].
    pub(super) fn bar_if_top(&self) -> Option<StripBar> {
        self.on_top().then(|| self.strip_bar())
    }

    /// Where page coordinates start, in sidebar coordinates: the tab row's
    /// corner in the strip, the sidebar's own corner on a side.
    pub(super) fn page_origin(&self) -> (f64, f64) {
        self.bar_if_top()
            .map_or((0.0, 0.0), |b| (b.tabs.x, b.tabs.y))
    }

    /// The space dots' targets, in sidebar coordinates. The strip has none:
    /// its space button switches spaces.
    pub(super) fn dot_targets(&self) -> Vec<Rect> {
        if self.on_top() {
            return Vec::new();
        }
        self.foot().dots
    }

    /// Frames of the strip, its pages, the bar buttons and the space dots.
    pub(super) fn apply_strip_frames(&self, chrome: &ChromeLayout) {
        let ui = &self.ui;
        let sb = chrome.sidebar;
        ui.sidebar_host.setFrame(ns_rect(sb));
        ui.sidebar_host.set_radius(0.0);
        ui.sidebar_host.set_shadow(chrome.sidebar_floats);
        ui.sidebar_host.set_outline(None);
        ui.sidebar_edge.setHidden(true);
        ui.glass.close();
        ui.sidebar_host.set_shadow_notch(None);
        let local = Rect::new(0.0, 0.0, sb.width, sb.height);
        ui.glass.paper.setFrame(ns_rect(local));
        ui.glass.paper.set_radius(0.0);
        ui.sidebar_bg.setFrame(ns_rect(local));
        ui.sidebar_bg.set_radius(0.0);
        ui.sidebar_bg.set_clips(false);
        ui.sidebar.setFrame(ns_rect(local));
        self.apply_downloads_card(chrome);

        let bar = self.strip_bar();
        ui.pages_clip.setFrame(ns_rect(bar.tabs));
        ui.list_scroller.setHidden(true);
        ui.essentials.setFrame(ns_rect(bar.tabs));
        let active = self.browser.active_space_index();
        let offset = self.swipe_offset();
        let dragged = self.drag.filter(|d| d.active).map(|d| d.item);
        for (index, space) in self.browser.spaces().iter().enumerate() {
            let Some(page) = ui.pages.get(&space.id()) else {
                continue;
            };
            page.view.setFrame(ns_rect(layout::strip_page_frame(
                index, active, bar.tabs, offset,
            )));
            let layout = self.space_layout(space, sb.width, Some(&bar));
            // Your tabs scroll between the pinned ones and the "+".
            let (from, to) = layout.strip_view().unwrap_or_default();
            page.list
                .setFrame(ns_rect(Rect::new(from, 0.0, to - from, bar.tabs.height)));
            page.list.setBoundsOrigin(NSPoint::new(from, 0.0));
            super::sidebar::hang_rows(page, &layout, dragged);
            self.apply_agent_frames(page, space, &layout, chrome, dragged);
            if index == active {
                self.apply_tile_frames(&layout, dragged);
                self.apply_strip_edges(&layout, &bar, offset);
            }
            for (item, rect) in &layout.items {
                if Some(*item) == dragged || item.is_tile() {
                    continue;
                }
                if let Some(row) = page.rows.get(item) {
                    row.root.setFrame(ns_rect(*rect));
                }
            }
        }

        // The space button stands in for the sidebar's space row.
        ui.settings.setHidden(true);
        self.place_downloads_button(None);
        // The shelf's other tools sit at the toolbar row's end.
        ui.agents.setHidden(false);
        ui.agents_dot.setAlphaValue(1.0);
        self.place_agents_button(bar.agents);
        self.place_account_button(bar.account);
        self.place_update_button(bar.update);
        ui.new_space.setHidden(true);
        ui.bar_tag.setHidden(true);
        ui.space_name.setHidden(true);
        for dot in &ui.dots {
            dot.setHidden(true);
        }
        self.apply_strip_views(&bar);
        self.apply_panel_strip_frames(bar.panels);
    }
}
