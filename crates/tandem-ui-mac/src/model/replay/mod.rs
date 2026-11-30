//! The replay of an agent tab: a frame after each step, captioned with its trail
//! line, played back as a short video. Reading back only. See ADR 0034.
//!
//! Frames live here, in memory, on the agent tab. They go when the tab closes, when
//! a taken tab goes back to the human, when the setting is turned off, and when
//! tandem quits. They are never written anywhere but the video's temp file.

mod layout;
mod player;
mod timeline;
mod videos;

use std::collections::VecDeque;

use tandem_core::trail::Frame;

pub use layout::{Placed, VideoLayout, card_rect};
pub use player::{Player, player, step_at, ticks};
pub use timeline::{Picture, timeline};
pub use videos::Videos;

/// The most frames a tab keeps. Older ones go first.
pub const MAX_SHOTS: usize = 120;

/// The most JPEG bytes a tab keeps, 24 MB. Older frames go first.
pub const MAX_BYTES: usize = 24 * 1024 * 1024;

/// One frame of the replay, with the trail line of the step it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    /// The step's line in the trail, word for word.
    pub caption: String,
    /// The picture.
    pub frame: Frame,
}

/// The frames of one agent tab, oldest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Replay {
    shots: VecDeque<Shot>,
    bytes: usize,
    /// Goes up with every new frame, so a video made earlier can tell it is stale.
    version: u64,
}

// Marks are finite pixel positions, never NaN, so equality is total.
impl Eq for Replay {}

impl Replay {
    /// Adds a frame, dropping the oldest past [`MAX_SHOTS`] or [`MAX_BYTES`].
    pub fn push(&mut self, caption: impl Into<String>, frame: Frame) {
        self.bytes += frame.jpeg.len();
        self.shots.push_back(Shot {
            caption: caption.into(),
            frame,
        });
        // Always keeps the newest, however big.
        while self.shots.len() > 1 && (self.shots.len() > MAX_SHOTS || self.bytes > MAX_BYTES) {
            if let Some(old) = self.shots.pop_front() {
                self.bytes -= old.frame.jpeg.len();
            }
        }
        self.version += 1;
    }

    /// Drops every frame.
    pub fn clear(&mut self) {
        self.shots.clear();
        self.bytes = 0;
        self.version += 1;
    }

    /// True when there is nothing to play.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.shots.is_empty()
    }

    /// How many frames there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.shots.len()
    }

    /// The frames, oldest first.
    #[must_use]
    pub fn shots(&self) -> Vec<Shot> {
        self.shots.iter().cloned().collect()
    }

    /// The newest frame.
    #[must_use]
    pub fn latest(&self) -> Option<&Shot> {
        self.shots.back()
    }

    /// Changes whenever the frames do.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// JPEG bytes held.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::Control;
    use tandem_core::trail::{Step, Target};

    use super::*;

    pub(super) fn frame(bytes: usize) -> Frame {
        Frame {
            jpeg: vec![0; bytes],
            width: 1280,
            height: 800,
            mark: None,
        }
    }

    #[test]
    fn old_frames_go_past_the_count_or_the_bytes() {
        let mut replay = Replay::default();
        assert!(replay.is_empty());
        for i in 0..MAX_SHOTS + 5 {
            replay.push(format!("step {i}"), frame(10));
        }
        assert_eq!(replay.len(), MAX_SHOTS);
        assert_eq!(replay.shots()[0].caption, "step 5");
        assert_eq!(replay.bytes(), MAX_SHOTS * 10);

        let big = MAX_BYTES / 3 + 1;
        let before = replay.version();
        replay.push("a", frame(big));
        replay.push("b", frame(big));
        replay.push("c", frame(big));
        assert!(replay.bytes() <= MAX_BYTES);
        assert_eq!(replay.latest().unwrap().caption, "c");
        assert_eq!(replay.shots()[0].caption, "b");
        assert!(replay.version() > before);

        replay.clear();
        assert!(replay.is_empty());
        assert_eq!(replay.bytes(), 0);
    }

    #[test]
    fn a_frame_takes_the_trail_line_of_its_step() {
        let mut b = crate::model::Browser::default();
        let tab = b.open_agent_tab("claude", "https://example.com/", "Example");
        // No step yet, so nothing to caption.
        b.push_frame(tab, frame(1)).unwrap();
        assert!(
            b.tab(tab)
                .unwrap()
                .agent
                .as_ref()
                .unwrap()
                .replay
                .is_empty()
        );
        b.push_step(
            tab,
            Step::Clicked {
                target: Some(Target::new("link", "History")),
            },
        )
        .unwrap();
        b.push_step(
            tab,
            Step::Landed {
                title: "History".into(),
                place: "example.com/history".into(),
            },
        )
        .unwrap();
        b.push_frame(tab, frame(1)).unwrap();
        let agent = b.tab(tab).unwrap().agent.clone().unwrap();
        assert_eq!(agent.replay.latest().unwrap().caption, "clicked History");

        // A human tab has no replay, and one given back loses its frames.
        let yours = b.open_tab("https://example.org/", "Yours");
        assert!(b.push_frame(yours, frame(1)).is_err());
        b.take_for_agent(yours, "codex").unwrap();
        b.push_step(yours, Step::Reload).unwrap();
        b.push_frame(yours, frame(1)).unwrap();
        b.set_control(yours, Control::Human).unwrap();
        assert!(b.give_back(yours));
        assert!(b.tab(yours).unwrap().agent.is_none());

        b.clear_frames();
        assert!(
            b.tab(tab)
                .unwrap()
                .agent
                .as_ref()
                .unwrap()
                .replay
                .is_empty()
        );
    }
}
