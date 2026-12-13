//! Resident apps: hidden tabs on the human's most used sites freeze instead of
//! unloading. Behind `TANDEM_RESIDENT_APPS`, off by default.
//!
//! A tab that unloads loads again when the human comes back: its server round
//! trips and its boot script run again, a second or more for a web app. A frozen
//! page keeps its renderer, runs no task, and shows at once. It costs the memory
//! the hidden page held, so only a handful of tabs freeze: one per site, on the
//! sites history says the human uses most. Every other tab unloads as before,
//! and memory pressure still unloads frozen tabs, largest first. Tabs freeze
//! only while macOS counts at least [`PLENTY_FREE_PERCENT`] of memory as free,
//! so the memory is spent only when nothing else wants it. Below that, frozen
//! tabs unload as any other idle tab does.
//!
//! [`frequent_sites`] picks the sites from history and [`pick`] the tabs to
//! freeze from those due to unload. This is plain data. The chrome asks the
//! page to freeze and tells [`super::IdleTabs`].

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use tandem_core::TabId;
use tandem_history::HistoryEntry;
use tandem_history::frecency::frecency;
use url::Url;

/// Tabs that may sit frozen when the flag is `1`: the most used site's.
pub const DEFAULT_COUNT: usize = 1;

/// The least share of memory macOS must count as free, 0 to 100, for tabs to
/// freeze. Below it, idle tabs unload as before.
pub const PLENTY_FREE_PERCENT: u8 = 50;

/// True when `free_percent`, the share of memory macOS counts as free, leaves
/// room for frozen tabs. Unknown counts as not.
#[must_use]
pub fn plenty(free_percent: Option<u8>) -> bool {
    free_percent.is_some_and(|free| free >= PLENTY_FREE_PERCENT)
}

/// The most tabs the flag may keep frozen, whatever it says.
pub const MAX_COUNT: usize = 12;

/// Fewest visits by the human, summed over a site's pages, before the site
/// counts as one they use often.
pub const MIN_VISITS: u32 = 3;

/// How long the picked sites last before history is read again.
pub const REFRESH: Duration = Duration::from_secs(10 * 60);

/// How long a pick with fewer sites than the limit lasts, as on a new profile
/// whose history is still filling.
pub const REFRESH_SHORT: Duration = Duration::from_secs(60);

/// How many tabs may sit frozen, from the flag's value: `1` for
/// [`DEFAULT_COUNT`], a number above 1 for that many up to [`MAX_COUNT`], and
/// unset, `0` or anything else for none.
#[must_use]
pub fn count(value: Option<&str>) -> usize {
    match value.map(str::trim) {
        Some("1") => DEFAULT_COUNT,
        Some(n) => n.parse::<usize>().map_or(0, |n| n.min(MAX_COUNT)),
        None => 0,
    }
}

/// The site a page belongs to: its host without a leading `www.`. Only `http`
/// and `https` pages have one.
#[must_use]
pub fn site(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// Up to `count` sites the human uses most, most used first: each site's
/// frecency summed over its pages at `now`, counting only sites with at least
/// [`MIN_VISITS`] visits by the human.
#[must_use]
pub fn frequent_sites(entries: &[HistoryEntry], now: SystemTime, count: usize) -> Vec<String> {
    let mut by_site: HashMap<String, (f64, u32)> = HashMap::new();
    for entry in entries.iter().filter(|e| e.human_visits > 0) {
        let Some(site) = site(&entry.url) else {
            continue;
        };
        let sum = by_site.entry(site).or_default();
        sum.0 += frecency(entry, now);
        sum.1 = sum.1.saturating_add(entry.human_visits);
    }
    let mut sites: Vec<(f64, String)> = by_site
        .into_iter()
        .filter(|(_, (_, visits))| *visits >= MIN_VISITS)
        .map(|(site, (score, _))| (score, site))
        .collect();
    sites.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    sites.into_iter().take(count).map(|(_, s)| s).collect()
}

/// Of `due`, the tabs about to unload in order, those that freeze instead: a
/// tab whose site is among `sites`, one tab per site, while fewer than `limit`
/// tabs are frozen. `site_of` gives each tab's site, and `frozen` the sites of
/// tabs frozen already.
#[must_use]
pub fn pick(
    due: &[TabId],
    site_of: impl Fn(TabId) -> Option<String>,
    sites: &[String],
    frozen: &[String],
    limit: usize,
) -> Vec<TabId> {
    let mut taken: Vec<String> = frozen.to_vec();
    let mut picked = Vec::new();
    for tab in due {
        if taken.len() >= limit {
            break;
        }
        let Some(site) = site_of(*tab) else {
            continue;
        };
        if sites.contains(&site) && !taken.contains(&site) {
            taken.push(site);
            picked.push(*tab);
        }
    }
    picked
}

/// The sites picked from history, and when, so history is read once in a while.
#[derive(Debug, Default)]
pub struct ResidentSites {
    /// Tabs that may sit frozen. Zero turns resident apps off.
    limit: usize,
    /// The sites picked, and when.
    picked: Option<(SystemTime, Vec<String>)>,
    /// Whether the Mac has memory to spare, from the last reading.
    plenty: bool,
}

impl ResidentSites {
    /// Up to `limit` tabs may sit frozen. Zero turns it off.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            picked: None,
            plenty: false,
        }
    }

    /// The Mac's latest reading: the share of memory it counts as free. Returns
    /// true when that turned tabs from may freeze to may not, so frozen tabs
    /// should unload as before.
    pub fn set_free(&mut self, free_percent: Option<u8>) -> bool {
        let was = self.plenty;
        self.plenty = plenty(free_percent);
        was && !self.plenty
    }

    /// True when tabs may freeze now: the flag is on and memory is plentiful.
    #[must_use]
    pub fn active(&self) -> bool {
        self.limit > 0 && self.plenty
    }

    /// Tabs that may sit frozen.
    #[must_use]
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// True when the sites need picking again at `now`: never picked, or picked
    /// [`REFRESH`] ago or more, or [`REFRESH_SHORT`] when fewer sites than the
    /// limit were found.
    #[must_use]
    pub fn stale(&self, now: SystemTime) -> bool {
        self.limit > 0
            && self.picked.as_ref().is_none_or(|(at, sites)| {
                let last = if sites.len() < self.limit {
                    REFRESH_SHORT
                } else {
                    REFRESH
                };
                now.duration_since(*at).unwrap_or_default() >= last
            })
    }

    /// Picks the sites again from `entries` at `now`.
    pub fn refresh(&mut self, entries: &[HistoryEntry], now: SystemTime) {
        self.picked = Some((now, frequent_sites(entries, now, self.limit)));
    }

    /// The sites picked last, most used first.
    #[must_use]
    pub fn sites(&self) -> &[String] {
        self.picked.as_ref().map_or(&[], |(_, s)| s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_history::Visitor;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn entry(url: &str, human: u32, days_ago: u32, now: SystemTime) -> HistoryEntry {
        HistoryEntry {
            url: url.to_owned(),
            title: String::new(),
            human_visits: human,
            agent_visits: 0,
            last_visit: now - DAY * days_ago,
            last_visitor: Visitor::Human,
        }
    }

    #[test]
    fn the_flag_reads_as_a_count() {
        assert_eq!(count(None), 0);
        assert_eq!(count(Some("0")), 0);
        assert_eq!(count(Some("1")), DEFAULT_COUNT);
        assert_eq!(count(Some(" 6 ")), 6);
        assert_eq!(count(Some("99")), MAX_COUNT);
        assert_eq!(count(Some("on")), 0);
    }

    #[test]
    fn a_site_is_its_host_without_www() {
        assert_eq!(
            site("https://www.youtube.com/watch?v=1").as_deref(),
            Some("youtube.com")
        );
        assert_eq!(
            site("https://app.slack.com/client").as_deref(),
            Some("app.slack.com")
        );
        assert_eq!(site("about:blank"), None);
        assert_eq!(site("file:///tmp/a.html"), None);
    }

    #[test]
    fn sites_sum_their_pages_and_rank_by_frecency() {
        let now = SystemTime::now();
        let entries = [
            entry("https://mail.test/inbox", 2, 0, now),
            entry("https://mail.test/thread/1", 2, 1, now),
            entry("https://news.test/", 3, 20, now),
            entry("https://www.video.test/", 9, 0, now),
        ];
        assert_eq!(
            frequent_sites(&entries, now, 4),
            vec!["video.test", "mail.test", "news.test"]
        );
        assert_eq!(frequent_sites(&entries, now, 1), vec!["video.test"]);
    }

    #[test]
    fn a_site_visited_rarely_or_only_by_agents_is_left_out() {
        let now = SystemTime::now();
        let mut agent = entry("https://crawled.test/", 0, 0, now);
        agent.agent_visits = 50;
        let entries = [entry("https://once.test/", 2, 0, now), agent];
        assert!(frequent_sites(&entries, now, 4).is_empty());
    }

    #[test]
    fn one_tab_per_site_freezes_up_to_the_limit() {
        let (a, b, c, d) = (TabId::new(), TabId::new(), TabId::new(), TabId::new());
        let sites_of: HashMap<TabId, &str> = [
            (a, "mail.test"),
            (b, "mail.test"),
            (c, "video.test"),
            (d, "other.test"),
        ]
        .into();
        let site_of = |t: TabId| sites_of.get(&t).map(|s| (*s).to_owned());
        let sites = vec!["mail.test".to_owned(), "video.test".to_owned()];
        assert_eq!(pick(&[a, b, c, d], site_of, &sites, &[], 4), vec![a, c]);
        assert_eq!(pick(&[a, b, c, d], site_of, &sites, &[], 1), vec![a]);
    }

    #[test]
    fn a_site_frozen_already_or_a_full_limit_freezes_nothing_more() {
        let site_of = |_: TabId| Some("mail.test".to_owned());
        let sites = vec!["mail.test".to_owned()];
        let frozen = vec!["mail.test".to_owned()];
        assert!(pick(&[TabId::new()], site_of, &sites, &frozen, 4).is_empty());
        let other = vec!["video.test".to_owned()];
        assert!(pick(&[TabId::new()], site_of, &sites, &other, 1).is_empty());
    }

    #[test]
    fn sites_are_read_again_after_a_while() {
        let now = SystemTime::now();
        let mut resident = ResidentSites::new(1);
        assert!(resident.stale(now));
        resident.refresh(&[entry("https://mail.test/", 5, 0, now)], now);
        assert_eq!(resident.sites(), ["mail.test"]);
        assert!(!resident.stale(now + REFRESH / 2));
        assert!(resident.stale(now + REFRESH));
        assert!(!ResidentSites::new(0).stale(now));
    }

    #[test]
    fn tabs_freeze_only_while_memory_is_plentiful() {
        assert!(!plenty(None));
        assert!(!plenty(Some(49)));
        assert!(plenty(Some(50)));
        let mut resident = ResidentSites::new(1);
        assert!(!resident.active());
        assert!(!resident.set_free(Some(70)));
        assert!(resident.active());
        assert!(!resident.set_free(Some(60)));
        assert!(resident.set_free(Some(30)));
        assert!(!resident.active());
        assert!(!resident.set_free(None));
        let mut off = ResidentSites::new(0);
        assert!(!off.set_free(Some(90)));
        assert!(!off.active());
    }

    #[test]
    fn a_short_pick_is_read_again_sooner() {
        let now = SystemTime::now();
        let mut resident = ResidentSites::new(4);
        resident.refresh(&[entry("https://mail.test/", 5, 0, now)], now);
        assert!(!resident.stale(now + REFRESH_SHORT / 2));
        assert!(resident.stale(now + REFRESH_SHORT));
    }
}
