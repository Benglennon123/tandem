//! The speaker on a tab row: it shows that a tab plays sound, and a click mutes it.
//!
//! It sits just left of the close button, or the agent's dot that shares its
//! spot, so it never moves on hover. Your tabs draw it in ink.
//! Agent tabs draw it in the accent, because color means agent.

use std::cell::Cell;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSImageView, NSView};
use objc2_foundation::NSString;
use tandem_core::TabId;

use super::{CLOSE_BUTTON, State};
use crate::mac::style::{color, ns_rect, symbol, symbol_view};
use crate::mac::views::{Fill, Surface};
use crate::model::TabAudio;
use crate::model::layout::{Rect, SpaceLayout, is_icon_row, tile_marker};
use crate::tokens::{Color, Weight, radius, space, text};

/// Edge of the speaker button. Matches the close button.
const SIZE: f64 = CLOSE_BUTTON;
/// Point size of the speaker in an icon's corner.
const CORNER_GLYPH: f64 = 7.0;

/// Left edge of the speaker in a row `width` points wide.
pub(super) fn slot_x(width: f64) -> f64 {
    width - space::S8 - CLOSE_BUTTON - SIZE
}

/// True when `x`, measured from the row's left edge, lands on the speaker.
pub(super) fn in_slot(x: f64, width: f64) -> bool {
    let left = slot_x(width);
    (left..left + SIZE).contains(&x)
}

/// What the speaker shows now, so the symbol is only swapped on change.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shown {
    muted: bool,
    agent: bool,
    icon_only: bool,
}

/// The speaker button on one tab row.
pub(super) struct Speaker {
    root: Retained<Surface>,
    icon: Retained<NSImageView>,
    shown: Cell<Option<Shown>>,
}

impl Speaker {
    /// Builds a hidden speaker inside `row`.
    pub(super) fn new(mtm: MainThreadMarker, row: &NSView) -> Self {
        let root = Surface::new(mtm, Fill::Clear, radius::CONTROL);
        root.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        root.setHidden(true);
        let icon = symbol_view(
            mtm,
            SPEAKER,
            text::CAPTION.size,
            Weight::Medium,
            Color::Ink2,
        );
        icon.setFrame(ns_rect(Rect::new(0.0, 0.0, SIZE, SIZE)));
        root.addSubview(&icon);
        row.addSubview(&root);
        Self {
            root,
            icon,
            shown: Cell::new(None),
        }
    }

    /// Shows the tab's sound state. On a row that is its icon alone the speaker
    /// sits in the icon's corner, on a plate so it reads there.
    pub(super) fn update(&self, row: &NSView, audio: TabAudio, agent: bool, icon_only: bool) {
        let on = audio.shown();
        self.root.setHidden(!on);
        if !on {
            return;
        }
        let bounds = row.bounds().size;
        let frame = if icon_only {
            tile_marker(Rect::new(0.0, 0.0, bounds.width, bounds.height))
        } else {
            Rect::new(
                slot_x(bounds.width),
                ((bounds.height - SIZE) / 2.0).round(),
                SIZE,
                SIZE,
            )
        };
        self.root.setFrame(ns_rect(frame));
        self.root
            .set_fill(if icon_only { Fill::Sheet } else { Fill::Clear });
        self.icon
            .setFrame(ns_rect(Rect::new(0.0, 0.0, frame.width, frame.height)));
        let glyph = if icon_only {
            CORNER_GLYPH
        } else {
            text::CAPTION.size
        };
        let now = Shown {
            muted: audio.muted,
            agent,
            icon_only,
        };
        if self.shown.replace(Some(now)) == Some(now) {
            return;
        }
        let name = if audio.muted { MUTED } else { SPEAKER };
        self.icon
            .setImage(symbol(name, glyph, Weight::Medium).as_deref());
        let tint = match (agent, audio.muted) {
            (true, _) => Color::Accent,
            (false, false) => Color::Ink2,
            (false, true) => Color::Ink3,
        };
        self.icon.setContentTintColor(Some(&color(tint)));
        let tip = if audio.muted {
            "Unmute tab  \u{2303}M"
        } else {
            "Mute tab  \u{2303}M"
        };
        self.root.setToolTip(Some(&NSString::from_str(tip)));
    }
}

/// Symbol for a tab playing sound.
const SPEAKER: &str = "speaker.wave.2.fill";
/// Symbol for a muted tab.
const MUTED: &str = "speaker.slash.fill";

impl State {
    /// The tab whose speaker lies under a sidebar point, if one shows there.
    pub(super) fn speaker_hit(&self, layout: &SpaceLayout, x: f64, y: f64) -> Option<TabId> {
        let tab = layout
            .items
            .iter()
            .find(|(i, r)| !i.is_tile() && r.contains(x, y))
            .and_then(|(item, rect)| Some((item.tab()?, *rect)))?;
        let (id, rect) = tab;
        let t = self.browser.tab(id)?;
        let on = if is_icon_row(rect.width) {
            tile_marker(rect).contains(x, y)
        } else {
            in_slot(x - rect.x, rect.width)
        };
        (t.audio.shown() && on).then_some(id)
    }

    /// Mutes or unmutes a tab and tells its page.
    pub(super) fn toggle_mute(&mut self, tab: TabId) {
        if let Ok(muted) = self.browser.toggle_muted(tab) {
            tracing::info!(%tab, muted, "tab mute changed");
            self.content.set_muted(tab, muted);
        }
    }

    /// Records whether a tab's page plays sound.
    pub(crate) fn set_tab_audio(&mut self, tab: TabId, playing: bool) {
        let changed = self
            .browser
            .tab(tab)
            .is_some_and(|t| t.audio.playing != playing);
        if changed && self.browser.set_audio_playing(tab, playing).is_ok() {
            tracing::info!(%tab, playing, "tab sound changed");
            if !playing {
                self.idle.sound_stopped(tab, std::time::Instant::now());
            }
            self.render(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_sits_left_of_close_and_the_agent_dot() {
        let w = 240.0;
        let left = slot_x(w);
        assert_eq!(left + SIZE, w - space::S8 - CLOSE_BUTTON);
        assert!(in_slot(left + 1.0, w));
        assert!(!in_slot(left + SIZE, w));
        assert!(!in_slot(w - 4.0, w), "the close button keeps its spot");
    }

    #[test]
    fn speaker_clears_the_close_hit_area() {
        // The layout's close hit area spans CLOSE_SIZE from the right edge.
        let w = 240.0;
        let right = slot_x(w) + SIZE;
        assert!(right <= w - crate::model::layout::CLOSE_SIZE);
    }
}
