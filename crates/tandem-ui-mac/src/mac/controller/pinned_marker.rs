//! The marker on a pinned tab that has left its pinned page.
//!
//! A small return arrow in ink-3 sits at the right of the row, left of the
//! speaker and the close button. Clicking it loads the pinned page again. It is
//! yours, so it stays in ink. The context menu offers the same, and "Replace
//! pinned page with current" to keep where you are.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSTextField, NSView};
use objc2_foundation::NSString;
use tandem_core::TabId;

use super::{CLOSE_BUTTON, ICON_TINY, State};
use crate::mac::style::{ns_rect, symbol_view};
use crate::mac::views::{Fill, Surface};
use crate::model::layout::{Rect, SpaceLayout};
use crate::tokens::{Color, Weight, radius, space};

/// Edge of the marker button. Matches the close button and the speaker.
const SIZE: f64 = CLOSE_BUTTON;

/// Left edge of the marker in a row `width` points wide, given whether the
/// speaker shows to its right.
pub(super) fn slot_x(width: f64, speaker: bool) -> f64 {
    let speaker = if speaker { SIZE } else { 0.0 };
    width - space::S8 - CLOSE_BUTTON - speaker - SIZE
}

/// Width left for a row's title, from `title_x` to whatever shows at the right.
pub(super) fn title_width(width: f64, title_x: f64, speaker: bool, marker: bool) -> f64 {
    let mut right = width - space::S8 - CLOSE_BUTTON;
    if speaker {
        right -= SIZE;
    }
    if marker {
        right -= SIZE;
    }
    (right - title_x).max(0.0)
}

/// The marker button on one tab row.
pub(super) struct Marker {
    root: Retained<Surface>,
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
        Self { root }
    }

    /// Shows or hides the marker and fits the title to what shows at the right.
    pub(super) fn update(
        &self,
        row: &NSView,
        shown: bool,
        speaker: bool,
        title: Option<&NSTextField>,
    ) {
        let bounds = row.bounds().size;
        self.root.setHidden(!shown);
        if shown {
            self.root.setFrame(ns_rect(Rect::new(
                slot_x(bounds.width, speaker),
                ((bounds.height - SIZE) / 2.0).round(),
                SIZE,
                SIZE,
            )));
        }
        if let Some(title) = title {
            let mut frame = title.frame();
            let width = title_width(bounds.width, frame.origin.x, speaker, shown);
            if (frame.size.width - width).abs() > 0.5 {
                frame.size.width = width;
                title.setFrame(frame);
            }
        }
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
    fn title_narrows_for_each_button() {
        let w = 240.0;
        let x = 32.0;
        let plain = title_width(w, x, false, false);
        assert_eq!(title_width(w, x, true, false), plain - SIZE);
        assert_eq!(title_width(w, x, true, true), plain - 2.0 * SIZE);
        assert_eq!(title_width(10.0, x, true, true), 0.0);
    }
}
