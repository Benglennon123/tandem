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
//! The page in front unloads too, once the human has been away for
//! [`AWAY_AFTER`]. Every other rule spares it, and the tab left last
//! waits for its own time. [`IdleTabs::look`] hears whether tandem is the active
//! app and whether the window can be seen. Hidden tabs wait for the app to be
//! inactive, see [`IdleTabs::due_away`]. The tabs on screen also wait for the
//! window to be out of sight, so a page read beside an editor stays, see
//! [`IdleTabs::front_away`].

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use tandem_core::TabId;

use super::browser::{Browser, Section};
use super::downloads::DownloadId;
use super::tab::Tab;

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

/// How long the human is away from tandem before the page in front unloads. In real
/// use most time away is in stretches of many hours, so a shorter wait saves little.
pub const AWAY_AFTER: Duration = Duration::from_secs(30 * 60);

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
    /// Time away from tandem before the tab in front and the one left last
    /// unload. `None` keeps them. See [`IdleTabs::front_away`].
    pub away: Option<Duration>,
}

impl Default for UnloadPolicy {
    fn default() -> Self {
        Self {
            after: Some(DEFAULT_AFTER),
            pressure_after: PRESSURE_AFTER,
            pressure_min_bytes: PRESSURE_MIN_BYTES,
            soon: None,
            away: None,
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
    /// The human has been away from tandem past the policy's time.
    Away,
    /// Its space moved to another profile, so it loads again in that one.
    Profile,
}

/// How many tabs one check unloaded, by reason.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unloaded {
    /// Off screen past the policy's time.
    pub idle: usize,
    /// The human was away past the policy's time.
    pub away: usize,
}

impl std::ops::AddAssign for Unloaded {
    fn add_assign(&mut self, other: Self) {
        self.idle += other.idle;
        self.away += other.away;
    }
}

/// What to do next with a tab on screen that nobody can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontStep {
    /// Ask its page for its picture and whether it holds unsent input. A later
    /// check decides.
    Ask(TabId),
    /// Unload it.
    Unload(TabId),
}

/// When each loaded tab left the screen, and what keeps tabs busy.
#[derive(Debug, Default)]
pub struct IdleTabs {
    policy: UnloadPolicy,
    /// Loaded tabs off screen, and when they went.
    hidden_at: HashMap<TabId, Instant>,
    /// Downloads in progress, by the tab that started them.
    downloading: HashMap<TabId, HashSet<DownloadId>>,
    /// Since when tandem has not been the active app. `None` while it is.
    inactive_since: Option<Instant>,
    /// Since when nobody could see the window: tandem inactive and the window
    /// covered, minimized or on another desktop.
    unseen_since: Option<Instant>,
    /// Tabs on screen that stopped playing sound, and when.
    silent_since: HashMap<TabId, Instant>,
    /// Tabs on screen whose page was asked while unseen, and when.
    asked: HashMap<TabId, Instant>,
}

impl IdleTabs {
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
        } else {
            self.silent_since.insert(tab, now);
        }
    }

    /// One look at the app and this window at `now`: whether tandem is the active
    /// app, and whether any part of the window can be seen.
    pub fn look(&mut self, app_active: bool, window_visible: bool, now: Instant) {
        if app_active {
            self.inactive_since = None;
        } else {
            self.inactive_since.get_or_insert(now);
        }
        if app_active || window_visible {
            self.seen();
        } else {
            self.unseen_since.get_or_insert(now);
        }
    }

    /// The window can be seen again. The time its page has been unseen starts over.
    pub fn seen(&mut self) {
        self.unseen_since = None;
        self.asked.clear();
    }

    /// The tab closed, moved away or unloaded. Forget it.
    pub fn forget(&mut self, tab: TabId) {
        self.hidden_at.remove(&tab);
        self.silent_since.remove(&tab);
        self.asked.remove(&tab);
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
        let mut due: Vec<(Instant, TabId)> = self
            .eligible(browser, after, now)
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
            .filter(|(id, _)| Some(*id) != next)
            .filter(|(id, _)| !is_kept(browser, *id))
            .filter(|(id, _)| !stay_live(*id))
            .map(|(id, at)| (at, id))
            .collect();
        due.sort();
        due.into_iter().map(|(_, id)| id).collect()
    }

    /// The hidden tabs to unload at `now` because the human has been away from
    /// tandem for the policy's `away`, oldest first. The tab left last is one of
    /// them. A tab must have been off screen for that long too. Pinned tabs,
    /// Essentials and tabs `stay_live` names wait for [`Self::due`]. With
    /// unloading turned off, or no `away`, none.
    pub fn due_away(
        &mut self,
        browser: &Browser,
        loaded: impl Fn(TabId) -> bool,
        stay_live: impl Fn(TabId) -> bool,
        now: Instant,
    ) -> Vec<TabId> {
        self.hidden_at
            .retain(|id, _| browser.tab(*id).is_some() && loaded(*id));
        let Some(away) = self.away_past(self.inactive_since, now) else {
            return Vec::new();
        };
        let mut due: Vec<(Instant, TabId)> = self
            .eligible(browser, away, now)
            .filter(|(id, _)| !is_kept(browser, *id) && !stay_live(*id))
            .map(|(id, at)| (at, id))
            .collect();
        due.sort();
        due.into_iter().map(|(_, id)| id).collect()
    }

    /// What to do at `now` with `front`, the loaded tabs on screen, once nobody
    /// has seen the window for the policy's `away`.
    ///
    /// Each page is asked first, and unloads at a later check unless `stay_live`
    /// names it then, such as for unsent input or a call. One that stays is asked
    /// again after another `away`. Never an agent's tab, a pinned tab or an
    /// Essential, one downloading, or one with sound now or within `away`.
    pub fn front_away(
        &mut self,
        browser: &Browser,
        front: &[TabId],
        stay_live: impl Fn(TabId) -> bool,
        now: Instant,
    ) -> Vec<FrontStep> {
        let Some(away) = self.away_past(self.unseen_since, now) else {
            return Vec::new();
        };
        let past = |at: &Instant| now.saturating_duration_since(*at) >= away;
        let mut steps = Vec::new();
        for id in front.iter().copied() {
            let free = browser.tab(id).is_some_and(|tab| !self.is_busy(tab))
                && !is_kept(browser, id)
                && self.silent_since.get(&id).is_none_or(past);
            if !free {
                continue;
            }
            if self.asked.get(&id).is_none_or(past) {
                self.asked.insert(id, now);
                steps.push(FrontStep::Ask(id));
            } else if !stay_live(id) {
                steps.push(FrontStep::Unload(id));
            }
        }
        steps
    }

    /// The policy's `away` if `since` is at least that long before `now`. With
    /// unloading turned off, never.
    fn away_past(&self, since: Option<Instant>, now: Instant) -> Option<Duration> {
        self.policy.after?;
        let away = self.policy.away?;
        (now.saturating_duration_since(since?) >= away).then_some(away)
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
                && !self.is_busy(tab)
                && now.saturating_duration_since(*at) >= after;
            idle.then_some((*id, *at))
        })
    }

    /// True while something needs the tab's page: an agent, sound or a download.
    fn is_busy(&self, tab: &Tab) -> bool {
        tab.agent.is_some() || tab.audio.playing || self.is_downloading(tab.id)
    }
}

/// True for a tab the human keeps on purpose: pinned, or an Essential.
fn is_kept(browser: &Browser, tab: TabId) -> bool {
    browser.is_essential(tab)
        || browser
            .position(tab)
            .is_some_and(|(section, _)| section == Section::Pinned)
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

    /// A browser with a tab left last, hidden at `start`, and a front tab, away
    /// after 30 minutes. Hidden tabs otherwise wait two hours.
    fn away_setup() -> (Browser, IdleTabs, TabId, TabId, Instant) {
        let (b, mut idle, last, front, start) = setup();
        idle.set_policy(UnloadPolicy {
            away: Some(30 * MIN),
            ..UnloadPolicy::after(Some(120 * MIN))
        });
        (b, idle, last, front, start)
    }

    #[test]
    fn the_front_tab_is_asked_then_unloads_once_unseen_long_enough() {
        let (b, mut idle, _, front, start) = away_setup();
        idle.look(false, false, start);
        let step = |idle: &mut IdleTabs, at| idle.front_away(&b, &[front], |_| false, start + at);
        assert!(step(&mut idle, 29 * MIN).is_empty());
        assert_eq!(step(&mut idle, 30 * MIN), [FrontStep::Ask(front)]);
        assert_eq!(step(&mut idle, 31 * MIN), [FrontStep::Unload(front)]);
    }

    #[test]
    fn a_window_in_sight_keeps_its_page_but_not_the_tab_left_last() {
        let (b, mut idle, last, front, start) = away_setup();
        // Beside an editor for an hour.
        idle.look(false, true, start);
        idle.look(false, true, start + 60 * MIN);
        let now = start + 60 * MIN;
        assert!(idle.front_away(&b, &[front], |_| false, now).is_empty());
        assert_eq!(idle.due_away(&b, |_| true, |_| false, now), [last]);
        // Covered from then on: the page gets its own 30 minutes.
        idle.look(false, false, now);
        let step = |idle: &mut IdleTabs, at| idle.front_away(&b, &[front], |_| false, now + at);
        assert!(step(&mut idle, 29 * MIN).is_empty());
        assert_eq!(step(&mut idle, 30 * MIN), [FrontStep::Ask(front)]);
    }

    #[test]
    fn coming_back_starts_the_time_away_over() {
        let (b, mut idle, _, front, start) = away_setup();
        idle.look(false, false, start);
        let now = start + 30 * MIN;
        assert_eq!(
            idle.front_away(&b, &[front], |_| false, now),
            [FrontStep::Ask(front)]
        );
        idle.look(true, false, now);
        assert!(idle.due_away(&b, |_| true, |_| false, now).is_empty());
        idle.look(false, false, now);
        let now = now + 29 * MIN;
        assert!(idle.front_away(&b, &[front], |_| false, now).is_empty());
        assert!(idle.due_away(&b, |_| true, |_| false, now).is_empty());
        // The page may have changed since, so it is asked again.
        assert_eq!(
            idle.front_away(&b, &[front], |_| false, now + MIN),
            [FrontStep::Ask(front)]
        );
    }

    #[test]
    fn a_page_that_must_stay_live_is_asked_again_later() {
        let (b, mut idle, last, front, start) = away_setup();
        idle.look(false, false, start);
        let step = |idle: &mut IdleTabs, at| idle.front_away(&b, &[front], |_| true, start + at);
        assert_eq!(step(&mut idle, 30 * MIN), [FrontStep::Ask(front)]);
        assert!(step(&mut idle, 31 * MIN).is_empty());
        assert_eq!(step(&mut idle, 60 * MIN), [FrontStep::Ask(front)]);
        let due = idle.due_away(&b, |_| true, |t| t == last, start + 60 * MIN);
        assert!(due.is_empty());
    }

    #[test]
    fn away_keeps_pins_essentials_agents_and_downloads() {
        let (mut b, mut idle, last, front, start) = away_setup();
        let now = start + 60 * MIN;
        idle.look(false, false, start);
        assert!(b.set_pinned(front, true).is_ok());
        assert!(b.add_essential(last, 0).is_ok());
        assert!(idle.front_away(&b, &[front], |_| false, now).is_empty());
        assert!(idle.due_away(&b, |_| true, |_| false, now).is_empty());
        assert!(b.set_pinned(front, false).is_ok());
        idle.download(front, DownloadId(1), true);
        assert!(idle.front_away(&b, &[front], |_| false, now).is_empty());
        idle.download(front, DownloadId(1), false);
        assert!(b.take_for_agent(front, "Claude").is_ok());
        assert!(idle.front_away(&b, &[front], |_| false, now).is_empty());
    }

    #[test]
    fn sound_in_front_keeps_the_page_until_quiet_for_as_long() {
        let (mut b, mut idle, _, front, start) = away_setup();
        idle.look(false, false, start);
        assert!(b.set_audio_playing(front, true).is_ok());
        let step = |b: &Browser, idle: &mut IdleTabs, at| {
            idle.front_away(b, &[front], |_| false, start + at)
        };
        assert!(step(&b, &mut idle, 60 * MIN).is_empty());
        assert!(b.set_audio_playing(front, false).is_ok());
        idle.sound_stopped(front, start + 60 * MIN);
        assert!(step(&b, &mut idle, 89 * MIN).is_empty());
        assert_eq!(step(&b, &mut idle, 90 * MIN), [FrontStep::Ask(front)]);
    }

    #[test]
    fn away_is_off_without_a_time_or_with_unloading_off() {
        let (b, mut idle, _, front, start) = away_setup();
        idle.look(false, false, start);
        let now = start + 600 * MIN;
        for policy in [
            UnloadPolicy::default(),
            UnloadPolicy {
                away: Some(30 * MIN),
                ..UnloadPolicy::after(None)
            },
        ] {
            idle.set_policy(policy);
            assert!(idle.front_away(&b, &[front], |_| false, now).is_empty());
            assert!(idle.due_away(&b, |_| true, |_| false, now).is_empty());
        }
    }
}
