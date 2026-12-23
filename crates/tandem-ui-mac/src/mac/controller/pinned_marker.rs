//! The marker on a pinned tab that has left its pinned page.
//!
//! A small return arrow in ink-3 sits at the right of the row, left of the
//! speaker and the close button. Clicking it loads the pinned page again. It is
//! yours, so it stays in ink. The context menu offers the same, and "Replace
//! pinned page with current" to keep where you are.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSImageView, NSView};
use objc2_foundation::NSString;
use tandem_core::TabId;

use super::{CLOSE_BUTTON, ICON_TINY, State};
use crate::mac::style::{ns_rect, symbol_view};
use crate::mac::views::{Fill, Surface};
use crate::model::layout::{Rect, SpaceLayout, is_icon_row, tile_marker};
use crate::tokens::{Color, Weight, radius, space};

/// Edge of the marker button. Matches the close button and the speaker.
const SIZE: f64 = CLOSE_BUTTON;

/// Left edge of the marker in a row `width` points wide, given whether the
/// speaker shows to its right.
pub(super) fn slot_x(width: f64, speaker: bool) -> f64 {
    let speaker = if speaker { SIZE } else { 0.0 };
    width - space::S8 - CLOSE_BUTTON - speaker - SIZE
}

/// What else a row shows beside its marker.
#[derive(Debug, Clone, Copy)]
pub(super) struct Beside {
    /// The speaker.
    pub(super) speaker: bool,
    /// The close button, or the agent's dot in its place.
    pub(super) end: bool,
    /// The row is its icon alone.
    pub(super) icon_only: bool,
}

/// Room a row's title keeps clear at the right for the `marker` and what is
/// `beside` it. The close button's place stays while either sits next to it.
pub(super) fn title_end(marker: bool, beside: Beside) -> f64 {
    let button = |on: bool| if on { SIZE } else { 0.0 };
    space::S8
        + button(beside.end || beside.speaker || marker)
        + button(beside.speaker)
        + button(marker)
}

/// The marker button on one tab row.
pub(super) struct Marker {
    root: Retained<Surface>,
    icon: Retained<NSImageView>,
}

impl Marker {
    /// Builds a hidden marker inside `row`.
    pub(super) fn new(mtm: MainThreadMarker, row: &NSView) -> Self {
        let root = Surface::new(mtm, Fill::Clear, radius::CONTROL);
        root.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        root.setHidden(true);
        let icon = symbol_view(
            mtm,
            "arrow.uturn.backward",
            ICON_TINY,
            Weight::Medium,
            Color::Ink3,
        );
        icon.setFrame(ns_rect(Rect::new(0.0, 0.0, SIZE, SIZE)));
        root.addSubview(&icon);
        root.setToolTip(Some(&NSString::from_str("Back to pinned page")));
        row.addSubview(&root);
        Self { root, icon }
    }

    /// Shows or hides the marker.
    pub(super) fn update(&self, row: &NSView, shown: bool, beside: Beside) {
        // An icon's corner holds one mark, and sound comes first.
        let shown = shown && !(beside.icon_only && beside.speaker);
        self.root.setHidden(!shown);
        if !shown {
            return;
        }
        let bounds = row.bounds().size;
        let frame = if beside.icon_only {
            tile_marker(Rect::new(0.0, 0.0, bounds.width, bounds.height))
        } else {
            Rect::new(
                slot_x(bounds.width, beside.speaker),
                ((bounds.height - SIZE) / 2.0).round(),
                SIZE,
                SIZE,
            )
        };
        self.root.setFrame(ns_rect(frame));
        self.icon
            .setFrame(ns_rect(Rect::new(0.0, 0.0, frame.width, frame.height)));
    }
}

impl State {
    /// The pinned tab whose marker lies under a sidebar point, if one shows there.
    pub(super) fn marker_hit(&self, layout: &SpaceLayout, x: f64, y: f64) -> Option<TabId> {
        let (item, rect) = layout
            .items
            .iter()
            .find(|(i, r)| !i.is_tile() && r.contains(x, y))?;
        let id = item.tab()?;
        let t = self.browser.tab(id)?;
        if !t.left_pinned_page() {
            return None;
        }
        if is_icon_row(rect.width) {
            return (!t.audio.shown() && tile_marker(*rect).contains(x, y)).then_some(id);
        }
        let left = rect.x + slot_x(rect.width, t.audio.shown());
        (left..left + SIZE).contains(&x).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_sits_left_of_the_speaker_and_close() {
        let w = 240.0;
        assert_eq!(slot_x(w, false) + SIZE, w - space::S8 - CLOSE_BUTTON);
        assert_eq!(slot_x(w, true) + 2.0 * SIZE, w - space::S8 - CLOSE_BUTTON);
        assert!(slot_x(w, false) + SIZE <= w - crate::model::layout::CLOSE_SIZE);
    }

    #[test]
    fn title_gives_room_to_each_button() {
        let beside = |end, speaker| Beside {
            speaker,
            end,
            icon_only: false,
        };
        assert_eq!(title_end(false, beside(false, false)), space::S8);
        let closes = title_end(false, beside(true, false));
        assert_eq!(closes, space::S8 + CLOSE_BUTTON);
        assert_eq!(title_end(false, beside(true, true)), closes + SIZE);
        assert_eq!(title_end(true, beside(true, true)), closes + 2.0 * SIZE);
        // Beside the empty place of a close button.
        assert_eq!(title_end(false, beside(false, true)), closes + SIZE);
    }
}
