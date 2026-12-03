//! A picker that shows each option: a row of tiles, each a small drawing of the
//! browser window with that option applied, named underneath.
//!
//! Where the parts sit is `model::settings_preview`. The tile you picked has an
//! ink ring around it, a gap away, an ink check on its corner and ink words.
//! The others have a `rule` hairline and `ink-2` words. It is your choice, so
//! never the accent. The marks move the moment you click.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSButton, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_settings::{Choice, index_of};

use super::{Cx, Flipped};
use crate::mac::style::{center_text, color, ns_rect, symbol_view};
use crate::mac::views::{Fill, Outline, Surface};
use crate::model::browser::EssentialsShape;
use crate::model::layout::Rect;
use crate::model::settings_preview::{MiniWindow, NAME_GAP, grid_cells, tiles};
use crate::model::sidebar::SidebarSide;
use crate::tokens::{Color, HAIRLINE, Weight, radius, space, text};

/// Width of the ink ring around the picked tile.
const PICKED: f64 = 2.0;
/// Space between a tile and its ring, so the ring reads against any drawing.
const RING_GAP: f64 = 3.0;
/// Size of the check on the picked tile.
const CHECK: f64 = 18.0;

/// What a drawing shows, besides the sidebar's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    /// Which edge the sidebar sits on.
    pub(super) side: SidebarSide,
    /// Forced light (`Some(false)`) or dark (`Some(true)`), or the app's own.
    pub(super) dark: Option<bool>,
    /// An agent at work: its tab row and the page are marked in this fill.
    pub(super) agent: Option<Fill>,
    /// One tab row waits for you, with a needs-you dot.
    pub(super) needs_you: bool,
    /// Light on the left half and dark on the right, for following the system.
    pub(super) halves: bool,
    /// The agent's page wears its outline, as a working agent's does.
    pub(super) ring: bool,
    /// Draws an Essentials grid of this shape instead of a window.
    pub(super) grid: Option<EssentialsShape>,
}

impl Look {
    /// The plain window: sidebar on the left, no agents.
    pub(super) const PLAIN: Self = Self {
        side: SidebarSide::Left,
        dark: None,
        agent: None,
        needs_you: false,
        halves: false,
        ring: false,
        grid: None,
    };
}

/// One tile: its drawing, the ring and check that mark it picked, and its name.
struct Tile {
    frame: Retained<Surface>,
    ring: Retained<Surface>,
    check: Retained<Surface>,
    name: Retained<NSTextField>,
}

/// Marks the tile at `picked` and clears the others.
fn mark(tiles: &[Tile], picked: usize) {
    for (i, tile) in tiles.iter().enumerate() {
        let on = i == picked;
        tile.frame.set_outline(Some(Outline {
            color: Color::Rule,
            width: HAIRLINE,
        }));
        tile.ring.setHidden(!on);
        tile.check.setHidden(!on);
        tile.name
            .setTextColor(Some(&color(if on { Color::Ink } else { Color::Ink2 })));
    }
}

/// A row of tiles for every option of `T`.
pub(super) struct Picker<T: Choice> {
    view: Retained<Flipped>,
    tiles: Rc<Vec<Tile>>,
    _option: std::marker::PhantomData<T>,
}

impl<T: Choice> Picker<T> {
    /// Builds the row `width` wide. `look` says how each option is drawn, and
    /// `pick` runs with the option clicked.
    pub(super) fn new(
        cx: &Rc<Cx>,
        width: f64,
        look: impl Fn(T) -> Look,
        pick: impl Fn(T) + 'static,
    ) -> Self {
        let mtm = cx.mtm;
        let view = Flipped::new(mtm);
        // Room around the row for the ring of the picked tile.
        let pad = RING_GAP + PICKED;
        let rects: Vec<Rect> = tiles(T::ALL.len(), width - 2.0 * pad)
            .into_iter()
            .map(|r| r.offset(pad, pad))
            .collect();
        let mut built = Vec::with_capacity(T::ALL.len());
        let mut buttons = Vec::with_capacity(T::ALL.len());
        for (option, rect) in T::ALL.iter().copied().zip(&rects) {
            let ring = Surface::new(mtm, Fill::Clear, radius::ROW + pad);
            ring.set_outline(Some(Outline {
                color: Color::Ink,
                width: PICKED,
            }));
            ring.setFrame(ns_rect(Rect::new(
                rect.x - pad,
                rect.y - pad,
                rect.width + 2.0 * pad,
                rect.height + 2.0 * pad,
            )));
            view.addSubview(&ring);

            let frame = Surface::new(mtm, Fill::Clear, radius::ROW);
            frame.setFrame(ns_rect(*rect));
            frame.set_clips(true);
            draw_tile(&frame, rect.width, rect.height, look(option));
            view.addSubview(&frame);

            let check = check_badge(mtm);
            check.setFrame(ns_rect(Rect::new(
                rect.max_x() - CHECK - space::S4,
                rect.y + space::S4,
                CHECK,
                CHECK,
            )));
            view.addSubview(&check);

            let name = cx.label(option.label(), text::SMALL, Color::Ink2);
            center_text(&name);
            let name_y = rect.max_y() + pad + NAME_GAP;
            name.setFrame(ns_rect(Rect::new(
                rect.x - NAME_GAP,
                name_y,
                rect.width + 2.0 * NAME_GAP,
                text::SMALL.line,
            )));
            view.addSubview(&name);

            let button = clear_button(
                cx,
                Rect::new(
                    rect.x,
                    rect.y,
                    rect.width,
                    name_y + text::SMALL.line - rect.y,
                ),
            );
            button.setToolTip(Some(&objc2_foundation::NSString::from_str(option.label())));
            view.addSubview(&button);
            buttons.push((option, button));
            built.push(Tile {
                frame,
                ring,
                check,
                name,
            });
        }
        let tiles = Rc::new(built);
        let pick = Rc::new(pick);
        for (option, button) in buttons {
            let pick = Rc::clone(&pick);
            let marked = Rc::clone(&tiles);
            cx.on_action(&button, move || {
                // The highlight moves with the click, before the setting saves.
                mark(&marked, index_of(option));
                pick(option);
            });
        }
        let height = rects.first().map_or(0.0, |r| r.max_y()) + pad + NAME_GAP + text::SMALL.line;
        view.set_height(height);
        let this = Self {
            view,
            tiles,
            _option: std::marker::PhantomData,
        };
        if let Some(first) = T::ALL.first() {
            this.select(*first);
        }
        this
    }

    /// The row's view. Its frame height is the row's height.
    pub(super) fn view(&self) -> &Flipped {
        &self.view
    }

    /// Marks `value` as picked.
    pub(super) fn select(&self, value: T) {
        mark(&self.tiles, index_of(value));
    }
}

/// An ink circle with a check in `sheet`, on the picked tile's corner.
fn check_badge(mtm: MainThreadMarker) -> Retained<Surface> {
    let badge = Surface::new(mtm, Fill::Status(Color::Ink), CHECK / 2.0);
    let icon = symbol_view(mtm, "checkmark", CHECK * 0.55, Weight::Medium, Color::Sheet);
    icon.setFrame(ns_rect(Rect::new(0.0, 0.0, CHECK, CHECK)));
    badge.addSubview(&icon);
    badge
}

/// A borderless, see-through button over a tile, so the whole tile clicks.
fn clear_button(cx: &Cx, rect: Rect) -> Retained<NSButton> {
    let button = cx.button("", || {});
    button.setBordered(false);
    button.setTransparent(true);
    button.setFrame(ns_rect(rect));
    button
}

/// Draws a tile's window, split light and dark down the middle if asked.
fn draw_tile(parent: &Surface, width: f64, height: f64, look: Look) {
    if !look.halves {
        draw(parent, 0.0, width, height, look);
        return;
    }
    let half = (width / 2.0).round();
    for (x, w, dark) in [(0.0, half, false), (half, width - half, true)] {
        let clip = Surface::new(parent.mtm(), Fill::Clear, 0.0);
        clip.set_clips(true);
        clip.setFrame(ns_rect(Rect::new(x, 0.0, w, height)));
        parent.addSubview(&clip);
        // The same window in both halves, shifted so the seam lines up.
        draw(
            &clip,
            -x,
            width,
            height,
            Look {
                dark: Some(dark),
                halves: false,
                ..look
            },
        );
    }
}

/// Draws a small browser window into `parent` at `x`, `width` by `height`.
fn draw(parent: &Surface, x: f64, width: f64, height: f64, look: Look) {
    let mtm = parent.mtm();
    let canvas = Surface::new(mtm, Fill::Paper, 0.0);
    canvas.setFrame(NSRect::new(
        NSPoint::new(x, 0.0),
        NSSize::new(width, height),
    ));
    force(&canvas, look.dark);
    parent.addSubview(&canvas);
    let add = |fill: Fill, r: Rect, corner: f64| {
        let s = Surface::new(mtm, fill, corner);
        s.setFrame(ns_rect(r));
        canvas.addSubview(&s);
        s
    };
    if let Some(shape) = look.grid {
        let cells = grid_cells(shape.columns(), shape.rows(), width, height);
        for cell in cells {
            add(
                Fill::Tile {
                    selected: false,
                    hovered: false,
                },
                cell,
                (cell.width * 0.2).round(),
            );
        }
        return;
    }
    let m = MiniWindow::new(width, height, look.side);
    for light in m.lights {
        add(Fill::Separator, light, light.width / 2.0);
    }
    add(Fill::Address { hovered: false }, m.address, 2.0);
    for (i, row) in m.rows.iter().enumerate() {
        let selected = i == 0;
        add(
            Fill::Row {
                selected,
                hovered: !selected,
            },
            *row,
            2.0,
        );
    }
    // An agent's page wears an outline: draw the accent just outside the sheet.
    if let Some(agent) = look.agent.filter(|_| look.ring) {
        let ring = Rect::new(
            m.sheet.x - 1.5,
            m.sheet.y - 1.5,
            m.sheet.width + 3.0,
            m.sheet.height + 3.0,
        );
        add(agent, ring, 5.5);
    }
    add(Fill::Sheet, m.sheet, 4.0);
    for line in m.lines {
        add(Fill::Separator, line, line.height / 2.0);
    }
    let dot = (m.rows[0].height - 2.0).max(2.0);
    let dot_at = |row: Rect| Rect::new(row.max_x() - dot - 2.0, row.y + 1.0, dot, dot);
    if let Some(agent) = look.agent {
        add(agent, dot_at(m.rows[1]), dot / 2.0);
    }
    if look.needs_you {
        add(Fill::Status(Color::NeedsYou), dot_at(m.rows[2]), dot / 2.0);
    }
}

/// Draws `view` and everything in it light or dark, whatever the app uses.
pub(super) fn force(view: &NSView, dark: Option<bool>) {
    // SAFETY: reading immutable framework constants.
    let name = dark.map(|d| unsafe {
        if d {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    });
    let appearance = name.and_then(NSAppearance::appearanceNamed);
    view.setAppearance(appearance.as_deref());
}
