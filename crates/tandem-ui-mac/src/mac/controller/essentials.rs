//! The Essentials grid: favicon tiles above every space.
//!
//! The model is `model::browser::essentials` and the geometry is
//! `model::layout::essentials`. Tiles live in one view above the pages, so they
//! hold still while spaces slide: every space shows the same tiles. A tile is
//! yours, so it stays in ink: the active one gets an ink outline, and a tile
//! that left its pinned page shows the return arrow in its corner.
//!
//! Slim tiles in even rows that span the sidebar edge to edge. Slots with no
//! tile are a `rule` hairline with no fill, so the grid reads as complete.
//! Tiles and slots are squircles: the corner radius follows the tile's size on
//! the continuous corner curve.
//!
//! Every icon is made to read on its tile (see `model::icon_fit`), and tiles
//! whose icons would look the same show letters instead.

use std::collections::HashMap;

use super::*;
use crate::model::MAX_ESSENTIALS;
use crate::model::icon_fit::{Fitted, look_alikes};
use crate::model::layout::{ESSENTIAL_ICON, SpaceLayout, tile_icon, tile_marker, tile_radius};

/// Views for one tile.
pub(super) struct TileViews {
    pub(super) root: Retained<Surface>,
    badge: Retained<Surface>,
    letter: Retained<NSTextField>,
    favicon: (Retained<NSImageView>, ShownFavicon),
    marker: Retained<NSImageView>,
}

fn build_tile(mtm: MainThreadMarker) -> TileViews {
    let root = Surface::new(
        mtm,
        Fill::Tile {
            selected: false,
            hovered: false,
        },
        radius::ROW,
    );
    let badge = Surface::new(mtm, Fill::Badge, BADGE_RADIUS);
    let letter = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink);
    center_text(&letter);
    place_label(&letter, 0.0, ESSENTIAL_ICON, ESSENTIAL_ICON);
    badge.addSubview(&letter);
    let favicon = NSImageView::initWithFrame(
        NSImageView::alloc(mtm),
        ns_rect(Rect::new(0.0, 0.0, ESSENTIAL_ICON, ESSENTIAL_ICON)),
    );
    favicon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    favicon.setHidden(true);
    badge.addSubview(&favicon);
    root.addSubview(&badge);
    let marker = symbol_view(
        mtm,
        "arrow.uturn.backward",
        ICON_TINY,
        Weight::Medium,
        Color::Ink3,
    );
    marker.setToolTip(Some(&NSString::from_str("Back to pinned page")));
    marker.setHidden(true);
    root.addSubview(&marker);
    TileViews {
        root,
        badge,
        letter,
        favicon: (favicon, RefCell::new(None)),
        marker,
    }
}

impl State {
    /// Adds pages to the end of the Essentials without showing them, as the welcome
    /// does. Stops when the grid is full. Returns how many were added.
    pub(crate) fn add_essential_pages(&mut self, pages: &[(String, String)]) -> usize {
        let added = pages
            .iter()
            .map_while(|(url, title)| self.browser.add_essential_page(url.clone(), title.clone()))
            .count();
        if added > 0 {
            self.render(ROWS_DURATION);
        }
        added
    }

    /// Creates tiles for new Essentials and drops tiles for ones that left.
    pub(super) fn sync_tiles(&mut self) {
        // Made before any tile, so the slots sit under them.
        while self.ui.slots.len() < MAX_ESSENTIALS {
            let slot = Surface::new(self.mtm, Fill::Clear, radius::ROW);
            slot.set_outline(Some(Outline {
                color: Color::Rule,
                width: HAIRLINE,
            }));
            slot.setHidden(true);
            self.ui.essentials.addSubview(&slot);
            self.ui.slots.push(slot);
        }
        let essentials = self.browser.essentials();
        self.ui.tiles.retain(|id, tile| {
            let keep = essentials.contains(id);
            if !keep {
                tile.root.removeFromSuperview();
            }
            keep
        });
        for id in essentials {
            if !self.ui.tiles.contains_key(id) {
                let tile = build_tile(self.mtm);
                self.ui.essentials.addSubview(&tile.root);
                self.ui.tiles.insert(*id, tile);
            }
        }
    }

    /// Favicons, stand-in letters and tooltips of every tile.
    pub(super) fn update_tile_content(&self) {
        let fitted: HashMap<TabId, Fitted> = self
            .ui
            .tiles
            .keys()
            .filter_map(|id| Some((*id, self.fitted_icon(self.browser.tab(*id)?))))
            .collect();
        let alike = look_alikes(&fitted.iter().map(|(id, f)| (*id, f)).collect::<Vec<_>>());
        for (id, tile) in &self.ui.tiles {
            let (Some(tab), Some(fitted)) = (self.browser.tab(*id), fitted.get(id)) else {
                continue;
            };
            // Look-alike tiles are usually pages of one site, so their letters
            // come from the title rather than the host.
            let twin = alike.contains(id);
            let image = if twin { None } else { fitted.image.as_ref() };
            let (view, shown) = &tile.favicon;
            let icon = show_favicon(view, shown, image);
            tile.letter.setHidden(icon);
            let letter = if twin { tab.title_badge() } else { tab.badge() };
            set_text(&tile.letter, &letter.to_string());
            tile.badge
                .set_fill(if icon { Fill::Clear } else { Fill::Badge });
            // Hover shows the title, as the brand asks of a tile with no text.
            tile.root
                .setToolTip(Some(&NSString::from_str(&tab.display_title())));
        }
    }

    /// Selection, hover and the return marker of every tile.
    pub(super) fn update_tile_fills(&self) {
        let active = self.browser.active_space().active();
        for (id, tile) in &self.ui.tiles {
            let selected = active == Some(*id);
            let hovered = self.hover == Some(SidebarHit::Item(SidebarItem::Essential(*id)));
            // Out over the page, the tile in hand is a card of its own.
            let card = selected || self.is_carried(SidebarItem::Essential(*id));
            tile.root.set_fill(Fill::Tile {
                selected: card,
                hovered,
            });
            // The active tile wears an ink outline. It is yours, so never the accent.
            let outline = selected.then_some(Outline {
                color: Color::Ink,
                width: HAIRLINE,
            });
            tile.root
                .set_outline(self.focus_outline(SidebarItem::Essential(*id), outline));
            let away = self.browser.tab(*id).is_some_and(|t| t.left_pinned_page());
            tile.marker.setHidden(!away);
        }
    }

    /// Frames of the tiles and their insides, and of the empty slots that
    /// complete the grid. `dragged` keeps the tile under the pointer where the
    /// drag put it.
    pub(super) fn apply_tile_frames(&self, layout: &SpaceLayout, dragged: Option<SidebarItem>) {
        let empty = layout
            .grid
            .as_ref()
            .map_or(&[][..], |g| &g.slots[g.tiles.len()..]);
        for (i, slot) in self.ui.slots.iter().enumerate() {
            let rect = empty.get(i);
            slot.setHidden(rect.is_none());
            if let Some(rect) = rect {
                slot.setFrame(ns_rect(*rect));
                slot.set_radius(tile_radius(*rect));
            }
        }
        for (id, tile) in &self.ui.tiles {
            let item = SidebarItem::Essential(*id);
            let Some(rect) = layout.rect_of(item) else {
                continue;
            };
            if Some(item) != dragged {
                tile.root.setFrame(ns_rect(rect));
            }
            tile.root.set_radius(tile_radius(rect));
            let icon = tile_icon(rect);
            let (x, y) = (
                ((rect.width - icon) / 2.0).round(),
                ((rect.height - icon) / 2.0).round(),
            );
            tile.badge.setFrame(ns_rect(Rect::new(x, y, icon, icon)));
            tile.favicon
                .0
                .setFrame(ns_rect(Rect::new(0.0, 0.0, icon, icon)));
            place_label(&tile.letter, 0.0, icon, icon);
            let local = Rect::new(0.0, 0.0, rect.width, rect.height);
            tile.marker.setFrame(ns_rect(tile_marker(local)));
        }
    }

    /// The tile whose return marker lies under a sidebar point, if one shows there.
    pub(super) fn tile_marker_hit(&self, layout: &SpaceLayout, x: f64, y: f64) -> Option<TabId> {
        let (item, rect) = layout
            .items
            .iter()
            .find(|(i, r)| i.is_tile() && r.contains(x, y))?;
        let id = item.tab()?;
        let away = self.browser.tab(id)?.left_pinned_page();
        (away && tile_marker(*rect).contains(x, y)).then_some(id)
    }
}
