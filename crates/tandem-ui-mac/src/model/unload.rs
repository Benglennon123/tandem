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
//!
//! Under memory pressure, [`IdleTabs::largest`] picks the hidden tabs whose pages
//! hold the most memory, without waiting for the usual time off screen.
//!
//! With `TANDEM_ONE_LIVE_PAGE`, [`IdleTabs::due_soon`] unloads quiet hidden tabs
//! after [`SOON_AFTER`] instead, so memory pays for the tab in front and the one
//! the human most likely returns to, the tab they left last. A tab stays on the
//! usual time when it is pinned or an Essential, or when the window says it must
//! stay live: a call, unsent input, or no picture to show on return.
//!
//! With `TANDEM_RESIDENT_APPS`, a tab on one of the human's most used sites
//! freezes instead, see [`super::resident`]. [`IdleTabs::frozen`] marks it, so
//! [`IdleTabs::due`] and [`IdleTabs::due_soon`] pass it over while
//! [`IdleTabs::largest`] can still unload it under memory pressure.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use tandem_core::TabId;

use super::browser::{Browser, Section};
use super::downloads::DownloadId;

/// How long a tab stays loaded off screen when the human has not set a time.
pub const DEFAULT_AFTER: Duration = Duration::from_secs(10 * 60);

/// Under memory pressure, how long a tab must be off screen before it can unload.
/// A tab the human just left is likely the one they go back to.
pub const PRESSURE_AFTER: Duration = Duration::from_secs(60);

/// Under memory pressure, the least memory a tab's page must hold to unload. Less
/// is not worth losing the page's state for.
pub const PRESSURE_MIN_BYTES: u64 = 32 << 20;

/// With `TANDEM_ONE_LIVE_PAGE`, how long a quiet hidden tab stays loaded. Long
/// enough for a quick look at another tab and back, short enough that a tab left
/// for a while holds no renderer.
pub const SOON_AFTER: Duration = Duration::from_secs(120);

/// When tabs unload. `None` keeps every tab loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnloadPolicy {
    /// Time off screen before a tab unloads.
    pub after: Option<Duration>,
    /// Under memory pressure, time off screen before a tab can unload.
    pub pressure_after: Duration,
    /// Under memory pressure, the least a tab's page must hold to unload, in bytes.
    pub pressure_min_bytes: u64,
    /// Time off screen before a quiet tab unloads, ahead of `after`. `None` waits
    /// for `after`. See [`IdleTabs::due_soon`].
    pub soon: Option<Duration>,
}

impl Default for UnloadPolicy {
    fn default() -> Self {
        Self {
            after: Some(DEFAULT_AFTER),
            pressure_after: PRESSURE_AFTER,
            pressure_min_bytes: PRESSURE_MIN_BYTES,
            soon: None,
        }
    }
}

impl UnloadPolicy {
    /// Unloads after `after` off screen, or never, with the usual pressure rules.
    #[must_use]
    pub fn after(after: Option<Duration>) -> Self {
        Self {
            after,
            ..Self::default()
        }
    }
}

/// Why a tab gave its page back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnloadReason {
    /// Off screen past the policy's time.
    Idle,
    /// Among the largest hidden tabs under memory pressure.
    Pressure,
    /// Its space moved to another profile, so it loads again in that one.
    Profile,
}

/// When each loaded tab left the screen, and what keeps tabs busy.
#[derive(Debug, Default)]
pub struct IdleTabs {
    policy: UnloadPolicy,
    /// Loaded tabs off screen, and when they went.
    hidden_at: HashMap<TabId, Instant>,
    /// Downloads in progress, by the tab that started them.
    downloading: HashMap<TabId, HashSet<DownloadId>>,
    /// Hidden tabs frozen instead of unloaded, resident apps.
    frozen: HashSet<TabId>,
}

impl IdleTabs {
    /// Sets when tabs unload.
    pub fn set_policy(&mut self, policy: UnloadPolicy) {
        self.policy = policy;
    }

    /// A tab came on screen. It is not idle while shown, and showing a frozen
    /// page lets it run again.
    pub fn shown(&mut self, tab: TabId) {
        self.hidden_at.remove(&tab);
        self.frozen.remove(&tab);
    }

    /// A hidden tab froze instead of unloading. It stays loaded until it shows,
    /// closes, or memory pressure unloads it.
    pub fn frozen(&mut self, tab: TabId) {
        if self.hidden_at.contains_key(&tab) {
            self.frozen.insert(tab);
        }
    }

    /// Frozen tabs go back to unloading by their time off screen, as when the
    /// Mac runs short of memory.
    pub fn unfreeze_all(&mut self) {
        self.frozen.clear();
    }

    /// The tabs frozen now.
    pub fn frozen_tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.frozen.iter().copied()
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
        self.frozen.remove(&tab);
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
        let hidden = &self.hidden_at;
        self.frozen.retain(|id| hidden.contains_key(id));
        let Some(after) = self.policy.after else {
            return Vec::new();
        };
        let mut due: Vec<(Instant, TabId)> = self
            .eligible(browser, after, now)
            .filter(|(id, _)| !self.frozen.contains(id))
            .map(|(id, at)| (at, id))
            .collect();
        due.sort();
        due.into_iter().map(|(_, id)| id).collect()
    }

    /// The loaded tabs to unload early at `now`, oldest first: off screen for the
    /// policy's `soon`, and quiet. Never the tab left last, which is the likeliest
    /// next, a pinned tab or an Essential, or a tab `stay_live` names, such as one
    /// in a call or holding unsent input. Those wait for [`Self::due`]. With
    /// unloading turned off, or no `soon`, none.
    pub fn due_soon(
        &mut self,
        browser: &Browser,
        loaded: impl Fn(TabId) -> bool,
        stay_live: impl Fn(TabId) -> bool,
        now: Instant,
    ) -> Vec<TabId> {
        self.hidden_at
            .retain(|id, _| browser.tab(*id).is_some() && loaded(*id));
        let (Some(soon), Some(_)) = (self.policy.soon, self.policy.after) else {
            return Vec::new();
        };
        let next = self
            .hidden_at
            .iter()
            .max_by_key(|(id, at)| (**at, **id))
            .map(|(id, _)| *id);
        let mut due: Vec<(Instant, TabId)> = self
            .eligible(browser, soon, now)
            .filter(|(id, _)| Some(*id) != next && !self.frozen.contains(id))
            .filter(|(id, _)| {
                let pinned = browser
                    .position(*id)
                    .is_some_and(|(section, _)| section == Section::Pinned);
                !pinned && !browser.is_essential(*id)
            })
            .filter(|(id, _)| !stay_live(*id))
            .map(|(id, at)| (at, id))
            .collect();
        due.sort();
        due.into_iter().map(|(_, id)| id).collect()
    }

    /// Under memory pressure: up to `count` loaded tabs to unload at `now`, those
    /// whose pages hold the most memory first. `bytes` is each tab's share of its
    /// renderer, as [`shares`] works out. A tab must be off screen for the
    /// policy's `pressure_after`, [`PRESSURE_AFTER`] by default, and hold at least
    /// its `pressure_min_bytes`, [`PRESSURE_MIN_BYTES`]. With unloading turned
    /// off, none.
    pub fn largest(
        &mut self,
        browser: &Browser,
        loaded: impl Fn(TabId) -> bool,
        bytes: &HashMap<TabId, u64>,
        now: Instant,
        count: usize,
    ) -> Vec<TabId> {
        self.hidden_at
            .retain(|id, _| browser.tab(*id).is_some() && loaded(*id));
        if self.policy.after.is_none() {
            return Vec::new();
        }
        let mut big: Vec<(u64, TabId)> = self
            .eligible(browser, self.policy.pressure_after, now)
            .filter_map(|(id, _)| Some((*bytes.get(&id)?, id)))
            .filter(|(size, _)| *size >= self.policy.pressure_min_bytes)
            .collect();
        big.sort_by(|a, b| b.cmp(a));
        big.into_iter().take(count).map(|(_, id)| id).collect()
    }

    /// Hidden tabs that may unload after `after` off screen, with when they left.
    fn eligible<'a>(
        &'a self,
        browser: &'a Browser,
        after: Duration,
        now: Instant,
    ) -> impl Iterator<Item = (TabId, Instant)> + 'a {
        let active = browser.active_tab().map(|t| t.id);
        self.hidden_at.iter().filter_map(move |(id, at)| {
            let tab = browser.tab(*id)?;
            let idle = Some(*id) != active
                && tab.agent.is_none()
                && !tab.audio.playing
                && !self.downloading.contains_key(id)
                && now.saturating_duration_since(*at) >= after;
            idle.then_some((*id, *at))
        })
    }
}

/// Each tab's share of its renderer's memory: the renderer's bytes split evenly
/// between the tabs it runs. `renderers` maps each loaded tab to its renderer's
/// process ID, and `sizes` each process ID to its footprint. Tabs whose renderer
/// is unknown or unmeasured are left out.
#[must_use]
pub fn shares(renderers: &HashMap<TabId, i32>, sizes: &HashMap<i32, u64>) -> HashMap<TabId, u64> {
    let mut tabs_per: HashMap<i32, u64> = HashMap::new();
    for pid in renderers.values() {
        *tabs_per.entry(*pid).or_default() += 1;
    }
    renderers
        .iter()
        .filter_map(|(tab, pid)| {
            let size = sizes.get(pid)?;
            Some((*tab, size / tabs_per.get(pid).copied().unwrap_or(1).max(1)))
        })
        .collect()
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
        assert!(idle.due(&b, |_| true, start + 9 * MIN).is_empty());
        assert_eq!(idle.due(&b, |_| true, start + 10 * MIN), vec![old]);
    }

    #[test]
    fn showing_a_tab_resets_its_clock() {
        let (b, mut idle, old, _, start) = setup();
        idle.shown(old);
        assert!(idle.due(&b, |_| true, start + 60 * MIN).is_empty());
        idle.hidden(old, start + 60 * MIN);
        assert!(idle.due(&b, |_| true, start + 69 * MIN).is_empty());
        assert_eq!(idle.due(&b, |_| true, start + 70 * MIN), vec![old]);
    }

    #[test]
    fn the_off_switch_keeps_every_tab() {
        let (b, mut idle, _, _, start) = setup();
        idle.set_policy(UnloadPolicy::after(None));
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
        assert!(idle.due(&b, |_| true, start + 69 * MIN).is_empty());
        assert_eq!(idle.due(&b, |_| true, start + 70 * MIN), vec![old]);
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

    const MB: u64 = 1 << 20;

    #[test]
    fn under_pressure_the_largest_hidden_tabs_unload_first() {
        let (mut b, mut idle, old, active, start) = setup();
        let big = b.open_tab("https://big.test/", "");
        let small = b.open_tab("https://small.test/", "");
        let fresh = b.open_tab("https://fresh.test/", "");
        assert!(b.activate(active).is_ok());
        idle.hidden(big, start);
        idle.hidden(small, start);
        idle.hidden(fresh, start + 2 * MIN);
        let bytes = HashMap::from([
            (old, 80 * MB),
            (big, 200 * MB),
            (small, 20 * MB),
            (fresh, 500 * MB),
            (active, 900 * MB),
        ]);
        let now = start + 2 * MIN;
        // The fresh tab left a moment ago, the small one is not worth it, and the
        // active one is in use.
        assert_eq!(idle.largest(&b, |_| true, &bytes, now, 3), vec![big, old]);
        assert_eq!(idle.largest(&b, |_| true, &bytes, now, 1), vec![big]);
        assert_eq!(
            idle.largest(&b, |_| true, &bytes, now + MIN, 1),
            vec![fresh]
        );
        idle.set_policy(UnloadPolicy::after(None));
        assert!(idle.largest(&b, |_| true, &bytes, now, 3).is_empty());
    }

    #[test]
    fn tabs_sharing_a_renderer_split_its_memory() {
        let (a, b, c) = (TabId::new(), TabId::new(), TabId::new());
        let renderers = HashMap::from([(a, 10), (b, 10), (c, 11)]);
        let sizes = HashMap::from([(10, 300 * MB), (12, 5 * MB)]);
        let shares = shares(&renderers, &sizes);
        assert_eq!(shares.get(&a), Some(&(150 * MB)));
        assert_eq!(shares.get(&b), Some(&(150 * MB)));
        assert_eq!(shares.get(&c), None);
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

    /// A browser with an active tab and `n` other human tabs, hidden one second
    /// apart from `start`, oldest first, with unloading soon on.
    fn soon_setup(n: usize) -> (Browser, IdleTabs, Vec<TabId>, Instant) {
        let mut b = Browser::default();
        let hidden: Vec<TabId> = (0..n)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        let active = b.open_tab("https://front.test/", "Front");
        let mut idle = IdleTabs::default();
        idle.set_policy(UnloadPolicy {
            soon: Some(SOON_AFTER),
            ..UnloadPolicy::default()
        });
        let start = Instant::now();
        for (i, tab) in hidden.iter().enumerate() {
            idle.hidden(*tab, start + Duration::from_secs(i as u64));
        }
        idle.shown(active);
        (b, idle, hidden, start)
    }

    #[test]
    fn quiet_tabs_unload_soon_except_the_one_left_last() {
        let (b, mut idle, hidden, start) = soon_setup(3);
        let now = start + Duration::from_secs(10);
        assert!(idle.due_soon(&b, |_| true, |_| false, now).is_empty());
        let now = start + SOON_AFTER + Duration::from_secs(5);
        assert_eq!(
            idle.due_soon(&b, |_| true, |_| false, now),
            vec![hidden[0], hidden[1]]
        );
    }

    #[test]
    fn soon_is_off_unless_the_policy_sets_it() {
        let (b, mut idle, _, start) = soon_setup(3);
        idle.set_policy(UnloadPolicy::default());
        assert!(
            idle.due_soon(&b, |_| true, |_| false, start + MIN)
                .is_empty()
        );
        idle.set_policy(UnloadPolicy {
            soon: Some(SOON_AFTER),
            ..UnloadPolicy::after(None)
        });
        assert!(
            idle.due_soon(&b, |_| true, |_| false, start + MIN)
                .is_empty()
        );
    }

    #[test]
    fn tabs_the_window_keeps_live_wait_for_the_usual_time() {
        let (b, mut idle, hidden, start) = soon_setup(3);
        let keep = hidden[0];
        let soon = idle.due_soon(
            &b,
            |_| true,
            |t| t == keep,
            start + SOON_AFTER + Duration::from_secs(5),
        );
        assert_eq!(soon, vec![hidden[1]]);
        assert_eq!(idle.due(&b, |_| true, start + 11 * MIN), hidden);
    }

    #[test]
    fn pinned_tabs_and_essentials_wait_for_the_usual_time() {
        let (mut b, mut idle, hidden, start) = soon_setup(3);
        assert!(b.set_pinned(hidden[0], true).is_ok());
        assert!(b.add_essential(hidden[1], 0).is_ok());
        assert!(
            idle.due_soon(&b, |_| true, |_| false, start + MIN)
                .is_empty()
        );
    }

    #[test]
    fn sound_and_downloads_still_keep_a_tab_soon() {
        let (mut b, mut idle, hidden, start) = soon_setup(3);
        assert!(b.set_audio_playing(hidden[0], true).is_ok());
        idle.download(hidden[1], DownloadId(1), true);
        assert!(
            idle.due_soon(&b, |_| true, |_| false, start + MIN)
                .is_empty()
        );
    }

    #[test]
    fn a_frozen_tab_never_comes_due_but_pressure_still_unloads_it() {
        let (b, mut idle, old, _, start) = setup();
        idle.frozen(old);
        assert!(idle.due(&b, |_| true, start + 60 * MIN).is_empty());
        let bytes = HashMap::from([(old, 200 * MB)]);
        assert_eq!(
            idle.largest(&b, |_| true, &bytes, start + 2 * MIN, 1),
            vec![old]
        );
        assert_eq!(idle.frozen_tabs().collect::<Vec<_>>(), vec![old]);
    }

    #[test]
    fn a_frozen_tab_shown_again_is_live_and_can_come_due_later() {
        let (b, mut idle, old, _, start) = setup();
        idle.frozen(old);
        idle.shown(old);
        assert_eq!(idle.frozen_tabs().count(), 0);
        idle.hidden(old, start + MIN);
        assert_eq!(idle.due(&b, |_| true, start + 11 * MIN), vec![old]);
    }

    #[test]
    fn unfrozen_tabs_come_due_by_their_old_time() {
        let (b, mut idle, old, _, start) = setup();
        idle.frozen(old);
        idle.unfreeze_all();
        assert_eq!(idle.due(&b, |_| true, start + 11 * MIN), vec![old]);
    }

    #[test]
    fn a_frozen_tab_is_passed_over_soon_too() {
        let (b, mut idle, hidden, start) = soon_setup(3);
        idle.frozen(hidden[0]);
        let soon = idle.due_soon(&b, |_| true, |_| false, start + SOON_AFTER + MIN);
        assert!(!soon.contains(&hidden[0]));
    }

    #[test]
    fn only_a_hidden_tab_can_freeze_and_a_closed_one_is_forgotten() {
        let (mut b, mut idle, old, active, start) = setup();
        idle.frozen(active);
        assert_eq!(idle.frozen_tabs().count(), 0);
        idle.frozen(old);
        assert!(b.close(old).is_ok());
        assert!(idle.due(&b, |_| true, start + 60 * MIN).is_empty());
        assert_eq!(idle.frozen_tabs().count(), 0);
    }
}
