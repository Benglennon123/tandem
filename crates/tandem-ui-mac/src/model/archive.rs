//! Auto-archive: closing human tabs nobody has looked at for a long time.
//!
//! [`StaleTabs`] remembers when each tab was last on screen. Tabs it has never
//! seen start their clock the first time it checks, so a fresh launch never
//! archives anything at once. Archived tabs go to the closed tabs list, where
//! "Reopen closed tab" brings them back.
//!
//! Only loose human tabs in the Tabs section are archived. Never archived: the
//! active tab, pinned tabs, Essentials, tabs in a folder, agent tabs, tabs
//! playing sound and tabs with a download in progress. See ADR 0045.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use tandem_core::TabId;

use super::browser::Browser;
use super::space::Section;

/// When each tab was last on screen, and how long until it is archived.
#[derive(Debug, Default)]
pub struct StaleTabs {
    /// Time unused before a tab is archived. `None` keeps every tab.
    after: Option<Duration>,
    /// When each tab was last on screen, or first noticed.
    seen: HashMap<TabId, Instant>,
}

impl StaleTabs {
    /// The time unused before a tab is archived, if archiving is on.
    #[must_use]
    pub fn after(&self) -> Option<Duration> {
        self.after
    }

    /// Sets the time unused before a tab is archived. `None` turns it off.
    pub fn set_after(&mut self, after: Option<Duration>) {
        self.after = after;
    }

    /// The tab was on screen at `now`: when it was shown and when it was hidden.
    pub fn seen(&mut self, tab: TabId, now: Instant) {
        self.seen.insert(tab, now);
    }

    /// The tabs to archive at `now`, least recently seen first.
    ///
    /// `busy` marks tabs that must stay, such as ones downloading. Tabs that left
    /// the model are forgotten, and new ones start their clock at `now`.
    pub fn due(
        &mut self,
        browser: &Browser,
        busy: impl Fn(TabId) -> bool,
        now: Instant,
    ) -> Vec<TabId> {
        self.seen.retain(|id, _| browser.tab(*id).is_some());
        let active = browser.active_tab().map(|t| t.id);
        if let Some(active) = active {
            self.seen.insert(active, now);
        }
        for tab in browser.tabs() {
            self.seen.entry(tab.id).or_insert(now);
        }
        let Some(after) = self.after else {
            return Vec::new();
        };
        let mut due: Vec<(Instant, TabId)> = self
            .seen
            .iter()
            .filter(|(id, at)| {
                let Some(tab) = browser.tab(**id) else {
                    return false;
                };
                Some(**id) != active
                    && tab.agent.is_none()
                    && !tab.audio.playing
                    && browser
                        .position(**id)
                        .is_some_and(|(s, _)| s == Section::Tabs)
                    && !browser.in_folder(**id)
                    && !busy(**id)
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

    const HOUR: Duration = Duration::from_secs(60 * 60);

    /// A browser with an old human tab and an active one, both first seen at `start`.
    fn setup() -> (Browser, StaleTabs, TabId, TabId, Instant) {
        let mut b = Browser::default();
        let old = b.open_tab("https://old.test/", "Old");
        let active = b.open_tab("https://new.test/", "New");
        let mut stale = StaleTabs::default();
        stale.set_after(Some(12 * HOUR));
        let start = Instant::now();
        assert!(stale.due(&b, |_| false, start).is_empty());
        (b, stale, old, active, start)
    }

    #[test]
    fn off_by_default() {
        let (b, mut stale, _, _, start) = setup();
        stale.set_after(None);
        assert_eq!(StaleTabs::default().after(), None);
        assert!(stale.due(&b, |_| false, start + 1000 * HOUR).is_empty());
    }

    #[test]
    fn an_unused_tab_is_archived_after_the_set_time() {
        let (b, mut stale, old, _, start) = setup();
        assert!(stale.due(&b, |_| false, start + 11 * HOUR).is_empty());
        assert_eq!(stale.due(&b, |_| false, start + 12 * HOUR), vec![old]);
    }

    #[test]
    fn seeing_a_tab_resets_its_clock() {
        let (b, mut stale, old, _, start) = setup();
        stale.seen(old, start + 6 * HOUR);
        assert!(stale.due(&b, |_| false, start + 12 * HOUR).is_empty());
        assert_eq!(stale.due(&b, |_| false, start + 18 * HOUR), vec![old]);
    }

    #[test]
    fn the_active_tab_is_never_archived() {
        let (b, mut stale, _, active, start) = setup();
        assert!(
            !stale
                .due(&b, |_| false, start + 99 * HOUR)
                .contains(&active)
        );
    }

    #[test]
    fn pinned_and_essential_tabs_stay() {
        let (mut b, mut stale, old, _, start) = setup();
        assert!(b.move_to(old, Section::Pinned, 0).is_ok());
        assert!(stale.due(&b, |_| false, start + 99 * HOUR).is_empty());
        assert!(b.add_essential(old, 0).is_ok());
        assert!(stale.due(&b, |_| false, start + 99 * HOUR).is_empty());
    }

    #[test]
    fn tabs_in_a_folder_stay() {
        let (mut b, mut stale, old, _, start) = setup();
        let folder = b.new_folder(&[old], Section::Tabs, None);
        assert!(matches!(folder, Ok(Some(_))));
        assert_eq!(b.position(old).map(|(s, _)| s), Some(Section::Tabs));
        assert!(stale.due(&b, |_| false, start + 99 * HOUR).is_empty());
    }

    #[test]
    fn agent_tabs_stay() {
        let (mut b, mut stale, old, _, start) = setup();
        let agent = b.open_agent_tab("Claude", "https://a.test/", "");
        stale.seen(agent, start);
        let due = stale.due(&b, |_| false, start + 99 * HOUR);
        assert!(!due.contains(&agent));
        assert!(due.contains(&old));
    }

    #[test]
    fn busy_and_playing_tabs_stay() {
        let (mut b, mut stale, old, _, start) = setup();
        assert!(stale.due(&b, |t| t == old, start + 99 * HOUR).is_empty());
        assert!(b.set_audio_playing(old, true).is_ok());
        assert!(stale.due(&b, |_| false, start + 99 * HOUR).is_empty());
    }

    #[test]
    fn new_tabs_start_their_clock_when_first_noticed() {
        let (mut b, mut stale, old, active, start) = setup();
        let late = b.open_tab("https://late.test/", "Late");
        assert!(b.activate(active).is_ok());
        assert_eq!(stale.due(&b, |_| false, start + 12 * HOUR), vec![old]);
        let due = stale.due(&b, |_| false, start + 24 * HOUR);
        assert!(due.contains(&late));
    }

    #[test]
    fn closed_tabs_are_forgotten_and_oldest_comes_first() {
        let (mut b, mut stale, old, _, start) = setup();
        let older = b.open_tab("https://older.test/", "");
        let active = b
            .tabs()
            .find(|t| t.url == "https://new.test/")
            .map(|t| t.id);
        if let Some(active) = active {
            assert!(b.activate(active).is_ok());
        }
        stale.seen(older, start - HOUR);
        assert_eq!(
            stale.due(&b, |_| false, start + 12 * HOUR),
            vec![older, old]
        );
        assert!(b.close(older).is_ok());
        assert!(stale.due(&b, |_| false, start + 12 * HOUR) == vec![old]);
        assert!(!stale.seen.contains_key(&older));
    }
}
