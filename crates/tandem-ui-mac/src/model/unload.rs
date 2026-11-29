//! Idle tab unloading: which loaded tabs can give their page back.
//!
//! A human tab that has not been shown for a while holds a whole renderer for
//! nothing. [`IdleTabs`] remembers when each tab was last on screen and picks the
//! ones to unload. The chrome keeps an unloaded tab's title, favicon and URL, and
//! loads its page again when the human selects it.
//!
//! Never unloaded: the active tab, agent tabs, tabs playing sound and tabs with a
//! download in progress. A tab's time off screen counts from when it was last
//! shown or last stopped playing sound, so music in a background tab is never
//! unloaded in the moment between two songs.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use tandem_core::TabId;

use super::browser::Browser;
use super::downloads::DownloadId;

/// How long a tab stays loaded off screen when the human has not set a time.
pub const DEFAULT_AFTER: Duration = Duration::from_secs(30 * 60);

/// When tabs unload. `None` keeps every tab loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnloadPolicy {
    /// Time off screen before a tab unloads.
    pub after: Option<Duration>,
}

impl Default for UnloadPolicy {
    fn default() -> Self {
        Self {
            after: Some(DEFAULT_AFTER),
        }
    }
}

/// When each loaded tab left the screen, and what keeps tabs busy.
#[derive(Debug, Default)]
pub struct IdleTabs {
    policy: UnloadPolicy,
    /// Loaded tabs off screen, and when they went.
    hidden_at: HashMap<TabId, Instant>,
    /// Downloads in progress, by the tab that started them.
    downloading: HashMap<TabId, HashSet<DownloadId>>,
}

impl IdleTabs {
    /// The current policy.
    #[must_use]
    pub fn policy(&self) -> UnloadPolicy {
        self.policy
    }

    /// Sets when tabs unload.
    pub fn set_policy(&mut self, policy: UnloadPolicy) {
        self.policy = policy;
    }

    /// A tab came on screen. It is not idle while shown.
    pub fn shown(&mut self, tab: TabId) {
        self.hidden_at.remove(&tab);
    }

    /// A loaded tab left the screen at `now`.
    pub fn hidden(&mut self, tab: TabId, now: Instant) {
        self.hidden_at.insert(tab, now);
    }

    /// A tab's page stopped playing sound at `now`. If it is off screen, its idle
    /// time starts again from `now`: a player between two songs is not idle.
    pub fn sound_stopped(&mut self, tab: TabId, now: Instant) {
        if let Some(at) = self.hidden_at.get_mut(&tab) {
            *at = now;
        }
    }

    /// The tab closed, moved away or unloaded. Forget it.
    pub fn forget(&mut self, tab: TabId) {
        self.hidden_at.remove(&tab);
    }

    /// A download from `tab` started, moved on or ended.
    pub fn download(&mut self, tab: TabId, id: DownloadId, in_progress: bool) {
        let ids = self.downloading.entry(tab).or_default();
        if in_progress {
            ids.insert(id);
        } else {
            ids.remove(&id);
        }
        if ids.is_empty() {
            self.downloading.remove(&tab);
        }
    }

    /// True while a download started by `tab` is in progress.
    #[must_use]
    pub fn is_downloading(&self, tab: TabId) -> bool {
        self.downloading.contains_key(&tab)
    }

    /// The loaded tabs to unload at `now`, oldest first.
    ///
    /// `loaded` says whether a tab has a page. Tabs that left the model are forgotten.
    pub fn due(
        &mut self,
        browser: &Browser,
        loaded: impl Fn(TabId) -> bool,
        now: Instant,
    ) -> Vec<TabId> {
        self.hidden_at
            .retain(|id, _| browser.tab(*id).is_some() && loaded(*id));
        self.downloading.retain(|id, _| browser.tab(*id).is_some());
        let Some(after) = self.policy.after else {
            return Vec::new();
        };
        let active = browser.active_tab().map(|t| t.id);
        let mut due: Vec<(Instant, TabId)> = self
            .hidden_at
            .iter()
            .filter(|(id, at)| {
                let Some(tab) = browser.tab(**id) else {
                    return false;
                };
                Some(**id) != active
                    && tab.agent.is_none()
                    && !tab.audio.playing
                    && !self.downloading.contains_key(id)
                    && now.saturating_duration_since(**at) >= after
            })
            .map(|(id, at)| (*at, *id))
            .collect();
        due.sort();
        due.into_iter().map(|(_, id)| id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    /// A browser with an active tab and one other human tab, hidden at `start`.
    fn setup() -> (Browser, IdleTabs, TabId, TabId, Instant) {
        let mut b = Browser::default();
        let old = b.open_tab("https://old.test/", "Old");
        let active = b.open_tab("https://new.test/", "New");
        let mut idle = IdleTabs::default();
        let start = Instant::now();
        idle.hidden(old, start);
        idle.shown(active);
        (b, idle, old, active, start)
    }

    #[test]
    fn a_tab_unloads_after_the_set_time_off_screen() {
        let (b, mut idle, old, _, start) = setup();
        assert!(idle.due(&b, |_| true, start + 29 * MIN).is_empty());
        assert_eq!(idle.due(&b, |_| true, start + 30 * MIN), vec![old]);
    }

    #[test]
    fn showing_a_tab_resets_its_clock() {
        let (b, mut idle, old, _, start) = setup();
        idle.shown(old);
        assert!(idle.due(&b, |_| true, start + 60 * MIN).is_empty());
        idle.hidden(old, start + 60 * MIN);
        assert!(idle.due(&b, |_| true, start + 80 * MIN).is_empty());
        assert_eq!(idle.due(&b, |_| true, start + 90 * MIN), vec![old]);
    }

    #[test]
    fn the_off_switch_keeps_every_tab() {
        let (b, mut idle, _, _, start) = setup();
        idle.set_policy(UnloadPolicy { after: None });
        assert!(idle.due(&b, |_| true, start + 600 * MIN).is_empty());
    }

    #[test]
    fn the_active_tab_never_unloads() {
        let (b, mut idle, _, active, start) = setup();
        // Even if it was somehow recorded as hidden.
        idle.hidden(active, start);
        assert!(!idle.due(&b, |_| true, start + 60 * MIN).contains(&active));
    }

    #[test]
    fn agent_tabs_never_unload() {
        let (mut b, mut idle, _, _, start) = setup();
        let agent = b.open_agent_tab("Claude", "https://a.test/", "");
        idle.hidden(agent, start);
        assert!(!idle.due(&b, |_| true, start + 60 * MIN).contains(&agent));
    }

    #[test]
    fn tabs_playing_sound_never_unload() {
        let (mut b, mut idle, old, _, start) = setup();
        assert!(b.set_audio_playing(old, true).is_ok());
        assert!(idle.due(&b, |_| true, start + 60 * MIN).is_empty());
        assert!(b.set_audio_playing(old, false).is_ok());
        assert_eq!(idle.due(&b, |_| true, start + 60 * MIN), vec![old]);
    }

    #[test]
    fn idle_time_starts_again_when_sound_stops() {
        let (mut b, mut idle, old, _, start) = setup();
        // Music plays in the background for an hour, then pauses between songs.
        assert!(b.set_audio_playing(old, true).is_ok());
        assert!(b.set_audio_playing(old, false).is_ok());
        idle.sound_stopped(old, start + 60 * MIN);
        assert!(idle.due(&b, |_| true, start + 61 * MIN).is_empty());
        assert!(idle.due(&b, |_| true, start + 89 * MIN).is_empty());
        assert_eq!(idle.due(&b, |_| true, start + 90 * MIN), vec![old]);
    }

    #[test]
    fn sound_stopping_on_screen_starts_no_clock() {
        let (_, mut idle, _, active, start) = setup();
        idle.sound_stopped(active, start);
        assert!(!idle.hidden_at.contains_key(&active));
    }

    #[test]
    fn tabs_downloading_wait_until_it_ends() {
        let (b, mut idle, old, _, start) = setup();
        idle.download(old, DownloadId(7), true);
        assert!(idle.due(&b, |_| true, start + 60 * MIN).is_empty());
        idle.download(old, DownloadId(7), false);
        assert_eq!(idle.due(&b, |_| true, start + 60 * MIN), vec![old]);
    }

    #[test]
    fn unloaded_and_closed_tabs_are_forgotten() {
        let (mut b, mut idle, old, _, start) = setup();
        assert!(idle.due(&b, |_| false, start + 60 * MIN).is_empty());
        idle.hidden(old, start);
        assert!(b.close(old).is_ok());
        assert!(idle.due(&b, |_| true, start + 60 * MIN).is_empty());
        assert!(idle.hidden_at.is_empty());
    }

    #[test]
    fn oldest_unloads_first() {
        let (mut b, mut idle, old, _, start) = setup();
        let older = b.open_tab("https://older.test/", "");
        // Opening a tab makes it active. Put the active tab back.
        let active = b
            .tabs()
            .find(|t| t.url == "https://new.test/")
            .map(|t| t.id);
        if let Some(active) = active {
            assert!(b.activate(active).is_ok());
        }
        idle.hidden(older, start - MIN);
        assert_eq!(idle.due(&b, |_| true, start + 60 * MIN), vec![older, old]);
    }
}
