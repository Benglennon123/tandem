//! Frames for an agent tab's replay. See ADR 0034.

use tandem_core::TabId;
use tandem_core::trail::Frame;

use super::Browser;
use crate::UiMacError;
use crate::model::trail::words;

impl Browser {
    /// Adds a frame to an agent tab's replay, captioned with the trail line of the
    /// step it shows: the latest action. With no action yet there is nothing to
    /// caption, so the frame is dropped. Fails for tabs no agent owns.
    pub fn push_frame(&mut self, tab: TabId, frame: Frame) -> Result<(), UiMacError> {
        let t = self.tab_mut(tab)?;
        let agent = t.agent.as_mut().ok_or(UiMacError::NotAgentTab(tab))?;
        if let Some(step) = agent.trail.last_step() {
            let caption = words(step);
            agent.replay.push(caption, frame);
        }
        Ok(())
    }

    /// Drops every agent tab's frames, as when the human turns replays off.
    pub fn clear_frames(&mut self) {
        for tab in self.tabs.values_mut() {
            if let Some(agent) = tab.agent.as_mut() {
                agent.replay.clear();
            }
        }
    }
}
