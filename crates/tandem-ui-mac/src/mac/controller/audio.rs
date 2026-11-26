//! The speaker on a tab row: it shows that a tab plays sound, and a click mutes it.
//!
//! It sits just left of the close button on your rows, and just left of the agent's
//! status on agent rows, so it never moves on hover. Your tabs draw it in ink.
//! Agent tabs draw it in the accent, because color means agent.

use std::cell::Cell;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSImageView, NSTextField, NSView};
use objc2_foundation::NSString;
use tandem_core::TabId;

use super::{CLOSE_BUTTON, STATUS_WIDTH, State};
use crate::mac::style::{color, ns_rect, symbol, symbol_view};
use crate::mac::views::{Fill, Surface};
use crate::model::TabAudio;
use crate::model::layout::{Rect, SpaceLayout};
use crate::tokens::{Color, Weight, radius, space, text};

/// Edge of the speaker button. Matches the close button.
const SIZE: f64 = CLOSE_BUTTON;

/// Left edge of the speaker in a row `width` points wide.
pub(super) fn slot_x(width: f64, agent: bool) -> f64 {
    let right = if agent { STATUS_WIDTH } else { CLOSE_BUTTON };
    width - space::S8 - right - SIZE
}

/// True when `x`, measured from the row's left edge, lands on the speaker.
pub(super) fn in_slot(x: f64, width: f64, agent: bool) -> bool {
    let left = slot_x(width, agent);
    (left..left + SIZE).contains(&x)
}

/// What the speaker shows now, so the symbol is only swapped on change.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shown {
    muted: bool,
    agent: bool,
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

    /// Shows the tab's sound state. Narrows the title while the speaker shows.
    pub(super) fn update(
        &self,
        row: &NSView,
        audio: TabAudio,
        agent: bool,
        title: Option<&NSTextField>,
    ) {
        let on = audio.shown();
        let was_on = !self.root.isHidden();
        if on != was_on {
            self.root.setHidden(!on);
            if let Some(title) = title {
                let mut frame = title.frame();
                frame.size.width += if on { -SIZE } else { SIZE };
                title.setFrame(frame);
            }
        }
        if !on {
            return;
        }
        let bounds = row.bounds().size;
        self.root.setFrame(ns_rect(Rect::new(
            slot_x(bounds.width, agent),
            ((bounds.height - SIZE) / 2.0).round(),
            SIZE,
            SIZE,
        )));
        let now = Shown {
            muted: audio.muted,
            agent,
        };
        if self.shown.replace(Some(now)) == Some(now) {
            return;
        }
        let name = if audio.muted { MUTED } else { SPEAKER };
        self.icon
            .setImage(symbol(name, text::CAPTION.size, Weight::Medium).as_deref());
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
        (t.audio.shown() && in_slot(x - rect.x, rect.width, t.agent.is_some())).then_some(id)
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
            self.render(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_sits_left_of_close_and_status() {
        let w = 240.0;
        let human = slot_x(w, false);
        assert_eq!(human + SIZE, w - space::S8 - CLOSE_BUTTON);
        let agent = slot_x(w, true);
        assert_eq!(agent + SIZE, w - space::S8 - STATUS_WIDTH);
        assert!(in_slot(human + 1.0, w, false));
        assert!(!in_slot(human + SIZE, w, false));
        assert!(
            !in_slot(w - 4.0, w, false),
            "the close button keeps its spot"
        );
    }

    #[test]
    fn speaker_clears_the_close_hit_area() {
        // The layout's close hit area spans CLOSE_SIZE from the right edge.
        let w = 240.0;
        let right = slot_x(w, false) + SIZE;
        assert!(right <= w - crate::model::layout::CLOSE_SIZE);
    }
}
