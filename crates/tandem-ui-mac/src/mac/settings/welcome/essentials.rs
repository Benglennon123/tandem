//! The welcome's Essentials step: the human's most visited sites, as a grid of
//! tiles to pick from.
//!
//! Suggestions come from history on a background thread, through a connection of
//! the picker's own, so they include what the import just merged. Each tile shows
//! its site's icon, fetched before any visit by the same service the sidebar
//! uses, and redrawn as icons arrive. Picking is `model::welcome::EssentialPicks`,
//! which keeps the picks within the room the Essentials grid has left. Each pick
//! joins the sidebar's own Essentials at once, and leaves them when unpicked.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::SystemTime;

use objc2::rc::Retained;
use objc2::{AllocAnyThread, MainThreadOnly};
use objc2_app_kit::{NSImage, NSImageScaling, NSImageView, NSTextField, NSView};
use objc2_foundation::{NSData, NSString};
use tandem_core::TabId;

use super::super::{BODY_WIDTH, Cx, Flipped, place_text};
use crate::mac::style::{center_text, color, ns_rect, set_text};
use crate::mac::views::{Fill, Outline, Surface};
use crate::mac::{CoverHost, IconWatcher, main_queue};

use crate::model::layout::{Rect, tile_radius};
use crate::model::welcome::{
    EssentialPicks, EssentialSuggestion, MAX_SUGGESTIONS, PICK_ICON, pick_grid, suggest_essentials,
};
use crate::tokens::{Color, HAIRLINE, space, text};

/// The outline of a picked tile, as on every other picker in tandem.
const PICKED: f64 = 2.0;
/// How faint a tile is when the grid has no room for it.
const NO_ROOM_ALPHA: f64 = 0.4;
/// Where the icon sits from a tile's top.
const ICON_TOP: f64 = space::S16;

/// One suggestion's tile.
struct Tile {
    suggestion: EssentialSuggestion,
    root: Retained<Surface>,
    icon: Retained<NSImageView>,
    /// The icon decoded now, so it is only decoded again on change.
    shown: RefCell<Option<Arc<[u8]>>>,
    letter: Retained<NSTextField>,
    name: Retained<NSTextField>,
}

/// The picker's view, its tiles and what is picked.
pub(super) struct EssentialsPicker {
    cx: Rc<Cx>,
    host: CoverHost,
    view: Retained<Flipped>,
    caption: Retained<NSTextField>,
    tiles: RefCell<Vec<Tile>>,
    picks: RefCell<EssentialPicks>,
    /// The Essentials the picker added, by URL.
    added: RefCell<HashMap<String, TabId>>,
    /// The step is on screen.
    showing: Cell<bool>,
    /// Lookups of history still running.
    loads: Cell<usize>,
    /// Runs each time suggestions have loaded.
    on_loaded: RefCell<Option<Box<dyn Fn()>>>,
    /// Redraws icons as they arrive, while the picker lives.
    watcher: RefCell<Option<IconWatcher>>,
}

impl EssentialsPicker {
    pub(super) fn new(cx: &Rc<Cx>, host: CoverHost) -> Rc<Self> {
        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            host,
            view: Flipped::new(cx.mtm),
            caption: cx.paragraph("", text::SMALL, Color::Ink2),
            tiles: RefCell::new(Vec::new()),
            picks: RefCell::new(EssentialPicks::default()),
            added: RefCell::new(HashMap::new()),
            showing: Cell::new(false),
            loads: Cell::new(0),
            on_loaded: RefCell::new(None),
            watcher: RefCell::new(None),
        });
        this.view.addSubview(&this.caption);
        let weak: Weak<Self> = Rc::downgrade(&this);
        let watcher: IconWatcher = Rc::new(move || {
            if let Some(this) = weak.upgrade() {
                this.show_icons();
            }
        });
        *this.watcher.borrow_mut() = Some(watcher);
        this.render();
        this
    }

    pub(super) fn view(&self) -> &NSView {
        &self.view
    }

    /// Sets what runs each time suggestions have loaded.
    pub(super) fn on_loaded(&self, f: impl Fn() + 'static) {
        *self.on_loaded.borrow_mut() = Some(Box::new(f));
    }

    /// True while suggestions are being looked up.
    pub(super) fn loading(&self) -> bool {
        self.loads.get() > 0
    }

    /// True when there is something to pick from.
    pub(super) fn any(&self) -> bool {
        !self.tiles.borrow().is_empty()
    }

    /// Says whether the step is on screen. The sites that start picked join the
    /// sidebar when the human first sees them here, never before.
    pub(super) fn set_showing(&self, showing: bool) {
        self.showing.set(showing);
        self.sync();
    }

    /// The Essentials that were there before the picker added any.
    fn others(&self) -> Vec<String> {
        let added = self.added.borrow();
        let mut urls = self.host.essential_urls();
        urls.retain(|u| !added.contains_key(u));
        urls
    }

    /// Loads suggestions from history, leaving out sites that are Essentials already.
    pub(super) fn load(self: &Rc<Self>) {
        self.loads.set(self.loads.get() + 1);
        let existing = self.others();
        let profile = self.cx.profile.clone();
        let weak: Weak<Self> = Rc::downgrade(self);
        main_queue::spawn(
            "tandem-welcome-essentials",
            move || {
                let entries = tandem_history::HistoryStore::open(&profile)
                    .and_then(|store| store.candidates("", SystemTime::now()));
                match entries {
                    Ok(entries) => suggest_essentials(&entries, &existing, MAX_SUGGESTIONS),
                    Err(error) => {
                        tracing::warn!(%error, "no essentials to suggest");
                        Vec::new()
                    }
                }
            },
            move |suggestions| {
                let Some(this) = weak.upgrade() else { return };
                this.loads.set(this.loads.get().saturating_sub(1));
                // An import that landed since has a newer look at history coming.
                if this.loading() {
                    return;
                }
                this.show(suggestions);
                if let Some(f) = this.on_loaded.borrow().as_ref() {
                    f();
                }
            },
        );
    }

    /// Every tile's view, in order, for the stage to report clicks on.
    pub(super) fn tile_views(&self) -> Vec<Retained<Surface>> {
        self.tiles.borrow().iter().map(|t| t.root.clone()).collect()
    }

    /// Picks or unpicks tile `i`, when the grid has room for it. The sidebar
    /// follows at once.
    pub(super) fn toggle(&self, i: usize) {
        if self.picks.borrow_mut().toggle(i) {
            self.sync();
        }
    }

    /// Makes the sidebar's Essentials match the picks, then shows the picks.
    fn sync(&self) {
        if self.showing.get() {
            let mut added = self.added.borrow_mut();
            let mut picks = self.picks.borrow_mut();
            for (i, tile) in self.tiles.borrow().iter().enumerate() {
                let site = &tile.suggestion;
                match (picks.is_picked(i), added.get(&site.url).copied()) {
                    (true, None) => match self.host.add_essential_page(&site.url, &site.title) {
                        Some(tab) => {
                            added.insert(site.url.clone(), tab);
                        }
                        // The grid filled up some other way.
                        None => {
                            picks.toggle(i);
                        }
                    },
                    (false, Some(tab)) => {
                        self.host.drop_essential_page(tab);
                        added.remove(&site.url);
                    }
                    _ => {}
                }
            }
        }
        self.show_picks();
    }

    fn show(&self, suggestions: Vec<EssentialSuggestion>) {
        let same = {
            let tiles = self.tiles.borrow();
            tiles.len() == suggestions.len()
                && tiles
                    .iter()
                    .zip(&suggestions)
                    .all(|(t, s)| t.suggestion == *s)
        };
        if same {
            return;
        }
        for tile in self.tiles.borrow_mut().drain(..) {
            tile.root.removeFromSuperview();
        }
        let others = self.others().len();
        let picks = {
            let added = self.added.borrow();
            if added.is_empty() {
                EssentialPicks::new(suggestions.len(), others)
            } else {
                let picked = suggestions.iter().map(|s| added.contains_key(&s.url));
                EssentialPicks::kept(picked.collect(), others)
            }
        };
        let urls: Vec<String> = suggestions.iter().map(|s| s.url.clone()).collect();
        let tiles: Vec<Tile> = suggestions.into_iter().map(|s| self.build(s)).collect();
        *self.picks.borrow_mut() = picks;
        *self.tiles.borrow_mut() = tiles;
        if let Some(watcher) = self.watcher.borrow().as_ref() {
            self.host.request_site_icons(&urls, watcher);
        }
        self.show_icons();
        self.sync();
        self.render();
        self.cx.relayout();
    }

    fn build(&self, suggestion: EssentialSuggestion) -> Tile {
        let mtm = self.cx.mtm;
        let root = Surface::new(
            mtm,
            Fill::Tile {
                selected: false,
                hovered: false,
            },
            0.0,
        );
        root.setToolTip(Some(&NSString::from_str(&suggestion.host)));
        let icon = NSImageView::initWithFrame(
            NSImageView::alloc(mtm),
            ns_rect(Rect::new(0.0, 0.0, PICK_ICON, PICK_ICON)),
        );
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        icon.setHidden(true);
        let initial = suggestion
            .host
            .chars()
            .find(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_default();
        let letter = self.cx.label(&initial, text::TITLE, Color::Ink2);
        center_text(&letter);
        let name = self.cx.label(&suggestion.title, text::SMALL, Color::Ink2);
        center_text(&name);
        root.addSubview(&icon);
        root.addSubview(&letter);
        root.addSubview(&name);
        self.view.addSubview(&root);
        Tile {
            suggestion,
            root,
            icon,
            shown: RefCell::new(None),
            letter,
            name,
        }
    }

    /// Shows each tile's site icon, or its letter until one arrives.
    fn show_icons(&self) {
        for tile in self.tiles.borrow().iter() {
            let png = self.host.site_icon(&tile.suggestion.url);
            let same = match (tile.shown.borrow().as_ref(), png.as_ref()) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if same {
                continue;
            }
            let image = png.as_ref().and_then(|bytes| {
                let data = NSData::with_bytes(bytes);
                NSImage::initWithData(NSImage::alloc(), &data)
            });
            tile.icon.setImage(image.as_deref());
            tile.icon.setHidden(image.is_none());
            tile.letter.setHidden(image.is_some());
            tile.shown.replace(png);
        }
    }

    /// Outlines the picked tiles and fades the ones there is no room for.
    fn show_picks(&self) {
        let picks = self.picks.borrow();
        for (i, tile) in self.tiles.borrow().iter().enumerate() {
            let on = picks.is_picked(i);
            tile.root.set_outline(Some(if on {
                Outline {
                    color: Color::Ink,
                    width: PICKED,
                }
            } else {
                Outline {
                    color: Color::Rule,
                    width: HAIRLINE,
                }
            }));
            tile.name
                .setTextColor(Some(&color(if on { Color::Ink } else { Color::Ink2 })));
            tile.root.setAlphaValue(if picks.can_toggle(i) {
                1.0
            } else {
                NO_ROOM_ALPHA
            });
        }
        set_text(&self.caption, &picks.caption());
    }

    fn render(&self) {
        let tiles = self.tiles.borrow();
        let frames = pick_grid(tiles.len(), BODY_WIDTH);
        let mut bottom: f64 = 0.0;
        for (tile, frame) in tiles.iter().zip(&frames) {
            tile.root.setFrame(ns_rect(*frame));
            tile.root.set_radius(tile_radius(*frame));
            let x = ((frame.width - PICK_ICON) / 2.0).round();
            let icon = Rect::new(x, ICON_TOP, PICK_ICON, PICK_ICON);
            tile.icon.setFrame(ns_rect(icon));
            let line = text::TITLE.line;
            tile.letter.setFrame(ns_rect(Rect::new(
                0.0,
                ICON_TOP + ((PICK_ICON - line) / 2.0).round(),
                frame.width,
                line,
            )));
            tile.name.setFrame(ns_rect(Rect::new(
                space::S8,
                ICON_TOP + PICK_ICON + space::S8,
                frame.width - 2.0 * space::S8,
                text::SMALL.line,
            )));
            bottom = bottom.max(frame.max_y());
        }
        let height = place_text(&self.caption, 0.0, bottom + space::S16, BODY_WIDTH);
        self.view.set_height(bottom + space::S16 + height);
    }
}
