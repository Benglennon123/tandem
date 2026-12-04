//! The tab strip: the sidebar laid across the top of the window, for the `Top`
//! sidebar setting. The geometry is `model::layout::strip`.
//!
//! The strip reuses the sidebar's pages, rows, tiles, agent rows, toolbar and
//! address bar. Only their frames change, and a point in the tab row is moved
//! into page coordinates before the shared page code sees it. What the strip
//! does its own way has its own views, in `views`: the space button, which
//! takes the place of the space name, dots and "+", and the downloads and
//! settings buttons at the toolbar row's end. The downloads shelf hangs in a
//! card under the downloads button and opens from it. `input` routes the
//! pointer.

mod input;
mod views;

use super::*;
use crate::model::Space;
use crate::model::downloads::shelf_layout;
use crate::model::layout::{SIDEBAR_PAD, SpaceLayout, StripBar};
use crate::model::sidebar::DEFAULT_WIDTH;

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
        let downloads = !self.downloads.model().shown().is_empty();
        let panels = crate::model::web_panel::layout::strip_width(self.panel_count());
        layout::strip_bar(
            width,
            self.strip_lights(),
            self.ui.strip.words.get(),
            downloads,
            panels,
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
            Some(bar) => {
                layout::layout_strip(space, self.browser.essentials(), bar.tabs.width, bar.center)
            }
            None => layout::layout_space(
                space,
                self.browser.essentials(),
                self.browser.essentials_shape(),
                width,
            ),
        }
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
        let count = self.browser.spaces().len();
        if self.on_top() {
            return Vec::new();
        }
        let (width, height) = self.sidebar_size();
        layout::space_dots(width, height, count)
    }

    /// Frames of the strip, its pages, the bar buttons and the space dots.
    pub(super) fn apply_strip_frames(&self, chrome: &ChromeLayout) {
        let ui = &self.ui;
        let sb = chrome.sidebar;
        ui.sidebar_host.setFrame(ns_rect(sb));
        ui.sidebar_host.set_radius(0.0);
        ui.sidebar_host.set_shadow(chrome.sidebar_floats);
        let local = Rect::new(0.0, 0.0, sb.width, sb.height);
        ui.sidebar_bg.setFrame(ns_rect(local));
        ui.sidebar_bg.set_radius(0.0);
        ui.sidebar_bg.set_clips(false);
        ui.sidebar.setFrame(ns_rect(local));
        self.apply_strip_shelf(chrome);

        let bar = self.strip_bar();
        ui.pages_clip.setFrame(ns_rect(bar.tabs));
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
            // The space button names the space.
            page.header.setHidden(true);
            let layout = self.space_layout(space, sb.width, Some(&bar));
            self.apply_agent_frames(page, space, &layout, chrome, dragged);
            if index == active {
                self.apply_tile_frames(&layout, dragged);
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

        // The space button stands in for the sidebar's bottom bar.
        ui.settings.setHidden(true);
        ui.agents.setHidden(true);
        // The strip has no agents button, so no dot either.
        ui.agents_dot.setAlphaValue(0.0);
        ui.new_space.setHidden(true);
        ui.bar_tag.setHidden(true);
        for dot in &ui.dots {
            dot.setHidden(true);
        }
        self.apply_strip_views(&bar);
        self.apply_panel_strip_frames(bar.panels);
    }

    /// Size the shelf lays out for: the sidebar's, or a sidebar's width under
    /// the strip.
    pub(super) fn shelf_size(&self) -> (f64, f64) {
        if self.on_top() {
            (DEFAULT_WIDTH, self.ui.root.bounds().size.height)
        } else {
            self.sidebar_size()
        }
    }

    /// Hangs the downloads shelf in its card under the downloads button. It
    /// shows while it is open, the strip shows and there are downloads.
    pub(super) fn apply_strip_shelf(&self, chrome: &ChromeLayout) {
        let card = &self.ui.shelf_card;
        let host = self.downloads.host();
        // SAFETY: reading the view hierarchy on the main thread.
        let parent = unsafe { host.superview() };
        if parent.as_deref() != Some(&**card) {
            host.removeFromSuperview();
            card.addSubview(host);
        }
        let (width, height) = self.shelf_size();
        let shelf = shelf_layout(self.downloads.model(), width, height);
        self.apply_shelf_layout(&shelf);
        let room = shelf.frame.height;
        let bar = self.strip_bar();
        let open = self.ui.strip.shelf_open.get();
        let Some(button) = bar.downloads.filter(|_| open && room > 0.0) else {
            card.setHidden(true);
            return;
        };
        card.setHidden(!self.sidebar.is_visible());
        let sb = chrome.sidebar;
        let pad = space::S4;
        // Under the button, its right edge in line with the button's.
        let right = (sb.x + button.max_x()).min(sb.max_x() - CONTENT_GAP);
        card.setFrame(ns_rect(Rect::new(
            right - width,
            sb.max_y() + pad,
            width,
            room + 2.0 * pad,
        )));
        host.setFrame(ns_rect(Rect::new(
            SIDEBAR_PAD,
            pad,
            shelf.frame.width,
            room,
        )));
    }

    /// Puts the shelf back on the sidebar's paper after the strip.
    pub(super) fn shelf_to_sidebar(&self) {
        let host = self.downloads.host();
        // SAFETY: reading the view hierarchy on the main thread.
        let parent = unsafe { host.superview() };
        if parent.as_deref() != Some(&**self.ui.sidebar_bg) {
            host.removeFromSuperview();
            self.ui.sidebar_bg.addSubview(host);
        }
        self.ui.shelf_card.setHidden(true);
    }
}

/// Room between the shelf's card and the window's right edge.
const CONTENT_GAP: f64 = layout::CONTENT_INSET;
