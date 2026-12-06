//! Loading ahead from the command bar: warming the top match's connection, and
//! loading it in a hidden page when it is a sure pick.
//!
//! As the human types, the bar's top match is the [`Target`]. Once it has held
//! still a moment, its site's connection is warmed. When it is a page the human
//! opens often and the typed text starts its address, it also loads in a hidden
//! page. Return then moves that live page into the new tab, as a quick window's
//! moves into a space. See ADR 0054.
//!
//! Hard limits: one page loading ahead at a time, dropped as soon as the top
//! match changes, the bar closes, or it waits too long. Only `http` and `https`
//! pages the human has visited, never in a private window, never in a tab an
//! agent drives, and never an address that looks like it does something, such
//! as signing out.
//!
//! This is plain data. The chrome runs [`Ahead`]'s clock and does its [`Step`]s.

use std::time::{Duration, Instant, SystemTime};

use tandem_core::TabId;
use tandem_history::HistoryEntry;
use tandem_history::frecency::frecency;
use url::Url;

use super::command::CommandMode;

/// The variable that turns loading ahead off, or stops it early for measuring.
pub const FLAG: &str = "TANDEM_LOAD_AHEAD";

/// How long the top match holds still before its connection is warmed.
pub const WARM_AFTER: Duration = Duration::from_millis(80);
/// How long the top match holds still before it loads ahead. Long enough to
/// skip the matches typing passes through.
pub const LOAD_AFTER: Duration = Duration::from_millis(250);
/// How long a page loaded ahead waits for Return before it is dropped.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// A site warmed this recently is not warmed again.
pub const WARM_AGAIN_AFTER: Duration = Duration::from_secs(60);
/// Fewest visits by the human before a page may load ahead.
pub const MIN_VISITS: u32 = 2;
/// Least frecency before a page may load ahead: two visits in the last month.
pub const MIN_FRECENCY: f64 = 100.0;
/// Fewest typed characters before a page may load ahead.
pub const MIN_TYPED: usize = 2;
/// Sites remembered as warmed.
const WARMED_KEPT: usize = 8;

/// How far ahead the command bar goes, from `TANDEM_LOAD_AHEAD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AheadMode {
    /// Nothing ahead: `0`, `false` or `off`.
    Off,
    /// Look hosts up only: `lookup`. For measuring.
    Lookup,
    /// Look hosts up and open connections: `warm`. For measuring.
    Warm,
    /// All of it, pages loaded ahead too. The default.
    Load,
}

impl AheadMode {
    /// The mode a `TANDEM_LOAD_AHEAD` value asks for.
    #[must_use]
    pub fn from_flag(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("0" | "false" | "off") => Self::Off,
            Some("warm") => Self::Warm,
            Some("lookup") => Self::Lookup,
            _ => Self::Load,
        }
    }

    /// `target` cut down to what this mode allows.
    #[must_use]
    pub fn limit(self, target: Option<Target>) -> Option<Target> {
        let mut t = target.filter(|_| self > Self::Off)?;
        t.connect &= self >= Self::Warm;
        t.load &= self >= Self::Load;
        Some(t)
    }
}

/// What the bar's top match offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The page Return opens.
    pub url: String,
    /// Its site: scheme, host and port, as `https://example.com/`.
    pub origin: String,
    /// Open a connection, not just look the host up. Only for sites visited before.
    pub connect: bool,
    /// Load the page itself ahead.
    pub load: bool,
}

/// The predictor's confidence in a page, given the typed text and the page's URL.
/// `None` when it cannot say yet.
pub type Predict<'a> = dyn Fn(&str, &str) -> Option<f32> + 'a;

/// Everything [`target`] reads about the bar.
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// Why the bar is open.
    pub mode: CommandMode,
    /// The trimmed text typed, without the inline completion.
    pub typed: &'a str,
    /// The highlighted row's page, if it opens one.
    pub url: Option<&'a str>,
    /// History rows the bar matched against.
    pub history: &'a [HistoryEntry],
    /// The bar is in a private window.
    pub private: bool,
    /// The tab Command L edits is an agent's.
    pub agent_tab: bool,
    /// Now, for frecency.
    pub now: SystemTime,
    /// The predictor's confidence that the human opens this page, when
    /// `TANDEM_PREDICT_AHEAD` is on. It then decides loading in place of the
    /// visits and frecency rule. See [`super::predict`].
    pub predicted: Option<f32>,
}

/// What the highlighted row offers, or `None` when nothing should be warmed.
#[must_use]
pub fn target(input: &Inputs<'_>) -> Option<Target> {
    if input.private || input.agent_tab {
        return None;
    }
    let searches = matches!(input.mode, CommandMode::NewTab | CommandMode::EditUrl(_));
    if !searches || input.typed.is_empty() {
        return None;
    }
    let url = input.url?;
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    let origin = format!("{}://{host}{port}/", parsed.scheme());
    let human = |e: &&HistoryEntry| e.human_visits > 0;
    let connect = input
        .history
        .iter()
        .filter(human)
        .any(|e| same_origin(&e.url, &origin));
    // A site's root often redirects, so history holds where it led. For the
    // root, the site's most visited page stands in for it.
    let root = parsed.path() == "/" && parsed.query().is_none();
    let visited = input
        .history
        .iter()
        .filter(|e| same_page(&e.url, url) || root && same_origin(&e.url, &origin))
        .max_by(|a, b| frecency(a, input.now).total_cmp(&frecency(b, input.now)));
    // A new tab only: loading ahead in place would cost the tab its history.
    let load = input.mode == CommandMode::NewTab
        && input.typed.chars().count() >= MIN_TYPED
        && match input.predicted {
            Some(confidence) => confidence >= super::predict::Budget::TYPED.min_confidence,
            None => visited.is_some_and(|e| {
                e.human_visits >= MIN_VISITS && frecency(e, input.now) >= MIN_FRECENCY
            }),
        }
        && starts_address(input.typed, &parsed)
        && !acts(&parsed);
    Some(Target {
        url: url.to_owned(),
        origin,
        connect,
        load,
    })
}

/// True when `a` and `b` are the same page, a trailing slash aside.
fn same_page(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// True when `url` is on `origin`, given as `scheme://host[:port]/`.
fn same_origin(url: &str, origin: &str) -> bool {
    url.starts_with(origin) || url == origin.trim_end_matches('/')
}

/// True when `typed` starts the page's address, past its scheme and `www.`:
/// the human is typing their way to this page, not a word in its title.
pub(crate) fn starts_address(typed: &str, url: &Url) -> bool {
    let full = url.as_str();
    let rest = full.split_once("://").map_or(full, |(_, r)| r);
    let bare = rest.strip_prefix("www.").unwrap_or(rest);
    let typed = typed.to_lowercase();
    let typed = typed.split_once("://").map_or(typed.as_str(), |(_, r)| r);
    let typed = typed.strip_prefix("www.").unwrap_or(typed);
    bare.to_lowercase().starts_with(typed)
}

/// Words in a path or query that say a page does something when it loads.
const ACTION_WORDS: &[&str] = &[
    "logout",
    "logoff",
    "signout",
    "signoff",
    "delete",
    "remove",
    "unsubscribe",
    "cancel",
    "checkout",
    "purchase",
    "pay",
    "buy",
    "order",
    "confirm",
    "approve",
    "accept",
    "decline",
    "reset",
    "verify",
    "activate",
    "deactivate",
    "revoke",
    "disconnect",
    "send",
    "submit",
];

/// Word pairs that say the same, such as `log-out`.
const ACTION_PAIRS: &[(&str, &str)] = &[("log", "out"), ("sign", "out"), ("log", "off")];

/// Query keys that carry a one-time code. Loading such a page uses it up.
const ONE_TIME_KEYS: &[&str] = &["token", "code", "otp", "nonce", "ticket", "key", "sig"];

/// True when loading `url` may do something: sign out, buy, delete, use up a
/// one-time link. Read from its path and query, never its host.
pub(crate) fn acts(url: &Url) -> bool {
    let path = url.path().to_lowercase();
    let query = url.query().unwrap_or_default().to_lowercase();
    let words: Vec<&str> = path
        .split(|c: char| !c.is_ascii_alphanumeric())
        .chain(query.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    let word = words.iter().any(|w| ACTION_WORDS.contains(w));
    let pair = words
        .windows(2)
        .any(|p| ACTION_PAIRS.contains(&(p[0], p[1])));
    let one_time = url
        .query_pairs()
        .any(|(k, _)| ONE_TIME_KEYS.contains(&k.to_lowercase().as_str()));
    word || pair || one_time
}

/// Something for the chrome to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Warm this site's connection. See [`Target::connect`].
    Warm {
        /// The site.
        origin: String,
        /// Open a connection, not just look the host up.
        connect: bool,
    },
    /// Load this page in a hidden page. Report its tab with [`Ahead::started`].
    Load(String),
    /// Drop this hidden page.
    Drop(TabId),
}

/// A page loading ahead.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Loading {
    tab: TabId,
    url: String,
    started: Instant,
}

/// The clock for loading ahead, for one window's command bar.
#[derive(Debug, Clone, Default)]
pub struct Ahead {
    /// The top match and when it became the top match.
    want: Option<(Target, Instant)>,
    /// Its site was warmed.
    warm_done: bool,
    /// It loaded ahead once already, and was dropped for waiting too long.
    load_done: bool,
    loading: Option<Loading>,
    /// Sites warmed lately, newest last.
    warmed: Vec<(String, Instant)>,
    /// Pages refused while the bar was open: they asked for a dialog, popup or
    /// the like. Not loaded ahead again until it closes.
    refused: Vec<String>,
}

impl Ahead {
    /// True when the top match is already `target`, so [`Ahead::aim`] would do nothing.
    #[must_use]
    pub fn aims_at(&self, target: Option<&Target>) -> bool {
        self.want.as_ref().map(|w| &w.0) == target
    }

    /// The top match is now `target`. A page loading ahead for another is dropped.
    pub fn aim(&mut self, target: Option<Target>, now: Instant) -> Vec<Step> {
        if self.aims_at(target.as_ref()) {
            return Vec::new();
        }
        self.want = target.map(|t| (t, now));
        self.warm_done = false;
        self.load_done = false;
        let keep = self
            .loading
            .as_ref()
            .zip(self.want.as_ref())
            .is_some_and(|(l, (w, _))| w.load && l.url == w.url);
        if keep {
            // Still the same page. It keeps loading.
            self.load_done = true;
            return Vec::new();
        }
        self.drop_loading().into_iter().collect()
    }

    /// What is due at `now`.
    pub fn tick(&mut self, now: Instant) -> Vec<Step> {
        let mut steps = Vec::new();
        if let Some(l) = &self.loading
            && now.duration_since(l.started) >= LOAD_TIMEOUT
        {
            tracing::debug!(tab = %l.tab, "load ahead waited too long");
            steps.extend(self.drop_loading());
        }
        let Some((target, since)) = &self.want else {
            return steps;
        };
        let held = now.duration_since(*since);
        if !self.warm_done && held >= WARM_AFTER {
            self.warm_done = true;
            self.warmed
                .retain(|(_, at)| now.duration_since(*at) < WARM_AGAIN_AFTER);
            if !self.warmed.iter().any(|(o, _)| *o == target.origin) {
                steps.push(Step::Warm {
                    origin: target.origin.clone(),
                    connect: target.connect,
                });
                self.warmed.push((target.origin.clone(), now));
                if self.warmed.len() > WARMED_KEPT {
                    self.warmed.remove(0);
                }
            }
        }
        if target.load && !self.load_done && self.loading.is_none() && held >= LOAD_AFTER {
            self.load_done = true;
            if !self.refused.contains(&target.url) {
                steps.push(Step::Load(target.url.clone()));
            }
        }
        steps
    }

    /// When [`Ahead::tick`] next has something to do, from `now`.
    #[must_use]
    pub fn next_tick(&self, now: Instant) -> Option<Duration> {
        let timeout = self
            .loading
            .as_ref()
            .map(|l| (l.started + LOAD_TIMEOUT).saturating_duration_since(now));
        let wanted = self.want.as_ref().and_then(|(t, since)| {
            let warm = (!self.warm_done).then_some(*since + WARM_AFTER);
            let load = (t.load && !self.load_done && self.loading.is_none())
                .then_some(*since + LOAD_AFTER);
            warm.into_iter()
                .chain(load)
                .min()
                .map(|at| at.saturating_duration_since(now))
        });
        timeout.into_iter().chain(wanted).min()
    }

    /// The chrome started loading `url` ahead in `tab`.
    pub fn started(&mut self, tab: TabId, url: String, now: Instant) {
        self.loading = Some(Loading {
            tab,
            url,
            started: now,
        });
    }

    /// Return opens `url` in a new tab. Hands over the page loading it ahead,
    /// if there is one. The caller moves it into the tab.
    pub fn take(&mut self, url: &str) -> Option<TabId> {
        let hit = self.loading.as_ref().is_some_and(|l| l.url == url);
        let tab = if hit {
            self.loading.take().map(|l| l.tab)
        } else {
            None
        };
        self.want = None;
        tab
    }

    /// The page loading ahead in `tab` asked for something it may not have, such
    /// as a dialog. Returns true if it was loading, and is now to be dropped.
    pub fn refuse(&mut self, tab: TabId) -> bool {
        let Some(l) = self.loading.take_if(|l| l.tab == tab) else {
            return false;
        };
        self.refused.push(l.url);
        true
    }

    /// The bar closed. Returns the page loading ahead, to drop.
    pub fn close(&mut self) -> Option<TabId> {
        self.want = None;
        self.refused.clear();
        self.loading.take().map(|l| l.tab)
    }

    fn drop_loading(&mut self) -> Option<Step> {
        self.loading.take().map(|l| Step::Drop(l.tab))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_history::Visitor;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn entry(url: &str, human: u32, days_ago: u32, now: SystemTime) -> HistoryEntry {
        HistoryEntry {
            url: url.into(),
            title: String::new(),
            human_visits: human,
            agent_visits: 0,
            last_visit: now - DAY * days_ago,
            last_visitor: Visitor::Human,
        }
    }

    fn inputs<'a>(typed: &'a str, url: &'a str, history: &'a [HistoryEntry]) -> Inputs<'a> {
        Inputs {
            mode: CommandMode::NewTab,
            typed,
            url: Some(url),
            history,
            private: false,
            agent_tab: false,
            now: SystemTime::UNIX_EPOCH + DAY * 1000,
            predicted: None,
        }
    }

    #[test]
    fn the_predictor_decides_loading_when_on() {
        // Visited once: the visits rule says no, a sure prediction says yes.
        let history = [entry("https://once.test/", 1, 0, now())];
        let mut i = inputs("onc", "https://once.test/", &history);
        assert!(!target(&i).unwrap().load);
        i.predicted = Some(0.4);
        assert!(target(&i).unwrap().load);
        // Visited often: a doubtful prediction says no.
        let history = [entry("https://github.com/", 12, 1, now())];
        let mut i = inputs("git", "https://github.com/", &history);
        i.predicted = Some(0.05);
        assert!(!target(&i).unwrap().load);
        // The other gates still hold.
        let mut i = inputs("g", "https://github.com/", &history);
        i.predicted = Some(1.0);
        assert!(!target(&i).unwrap().load);
        let mut i = inputs("mail", "https://mail.test/logout", &history);
        i.predicted = Some(1.0);
        assert!(!target(&i).unwrap().load);
    }

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + DAY * 1000
    }

    #[test]
    fn a_often_visited_page_typed_from_its_start_loads_ahead() {
        let history = [entry("https://github.com/", 12, 1, now())];
        let t = target(&inputs("git", "https://github.com/", &history)).unwrap();
        assert_eq!(t.origin, "https://github.com/");
        assert!(t.connect);
        assert!(t.load);
    }

    #[test]
    fn a_root_that_redirects_counts_its_sites_pages() {
        let history = [
            entry("https://en.wikipedia.org/wiki/Main_Page", 9, 1, now()),
            entry("https://en.wikipedia.org/wiki/Rare", 1, 1, now()),
        ];
        let root = target(&inputs("en.wiki", "https://en.wikipedia.org/", &history)).unwrap();
        assert!(root.load);
        // A deep page needs visits of its own.
        let deep = "https://en.wikipedia.org/wiki/Other";
        assert!(!target(&inputs("en.wiki", deep, &history)).unwrap().load);
    }

    #[test]
    fn typed_text_must_start_the_address() {
        let history = [entry("https://news.ycombinator.com/", 12, 1, now())];
        // "hacker" matches the title, not the address.
        let t = target(&inputs("hacker", "https://news.ycombinator.com/", &history)).unwrap();
        assert!(!t.load);
        assert!(t.connect);
        let t = target(&inputs(
            "www.news",
            "https://news.ycombinator.com/",
            &history,
        ))
        .unwrap();
        assert!(t.load);
        let t = target(&inputs(
            "https://news.y",
            "https://news.ycombinator.com/",
            &history,
        ));
        assert!(t.unwrap().load);
    }

    #[test]
    fn rare_old_or_unvisited_pages_only_warm() {
        let history = [
            entry("https://once.test/", 1, 1, now()),
            entry("https://old.test/", 3, 200, now()),
        ];
        let once = target(&inputs("once", "https://once.test/", &history)).unwrap();
        assert!(once.connect && !once.load);
        let old = target(&inputs("old", "https://old.test/", &history)).unwrap();
        assert!(old.connect && !old.load);
        let new = target(&inputs("new", "https://new.test/", &history)).unwrap();
        assert!(!new.connect && !new.load);
    }

    #[test]
    fn agent_visits_never_count_as_visited() {
        let mut e = entry("https://crawled.test/", 0, 1, now());
        e.agent_visits = 40;
        let history = [e];
        let t = target(&inputs("crawled", "https://crawled.test/", &history)).unwrap();
        assert!(!t.connect && !t.load);
    }

    #[test]
    fn one_typed_letter_does_not_load() {
        let history = [entry("https://github.com/", 12, 1, now())];
        let t = target(&inputs("g", "https://github.com/", &history)).unwrap();
        assert!(!t.load);
    }

    #[test]
    fn pages_that_act_never_load_ahead() {
        for url in [
            "https://mail.test/logout",
            "https://mail.test/account/sign-out",
            "https://mail.test/u/0/?action=delete",
            "https://shop.test/checkout",
            "https://news.test/unsubscribe?id=4",
            "https://app.test/login?token=abc",
            "https://app.test/Log_Out",
        ] {
            let history = [entry(url, 12, 1, now())];
            let t = target(&inputs("mail", url, &history)).unwrap();
            assert!(!t.load, "{url}");
        }
        // The host does not count, nor a word that only contains one.
        let url = "https://paypal.com/display";
        let history = [entry(url, 12, 1, now())];
        assert!(target(&inputs("payp", url, &history)).unwrap().load);
    }

    #[test]
    fn never_in_private_agent_tabs_or_off_the_web() {
        let history = [entry("https://github.com/", 12, 1, now())];
        let mut i = inputs("git", "https://github.com/", &history);
        i.private = true;
        assert_eq!(target(&i), None);
        let mut i = inputs("git", "https://github.com/", &history);
        i.mode = CommandMode::EditUrl(TabId::new());
        i.agent_tab = true;
        assert_eq!(target(&i), None);
        assert_eq!(target(&inputs("file", "file:///etc/hosts", &[])), None);
        assert_eq!(target(&inputs("tandem", "tandem://settings", &[])), None);
    }

    #[test]
    fn command_l_warms_but_never_loads_ahead() {
        let history = [entry("https://github.com/", 12, 1, now())];
        let mut i = inputs("git", "https://github.com/", &history);
        i.mode = CommandMode::EditUrl(TabId::new());
        let t = target(&i).unwrap();
        assert!(t.connect && !t.load);
        i.mode = CommandMode::History;
        assert_eq!(target(&i), None);
    }

    fn sure(url: &str) -> Target {
        Target {
            url: url.into(),
            origin: url.into(),
            connect: true,
            load: true,
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn warms_then_loads_once_the_match_holds_still() {
        let t0 = Instant::now();
        let mut ahead = Ahead::default();
        assert!(ahead.aims_at(None));
        assert!(ahead.aim(Some(sure("https://a.test/")), t0).is_empty());
        assert!(ahead.aims_at(Some(&sure("https://a.test/"))));
        assert!(ahead.tick(t0).is_empty());
        assert_eq!(ahead.next_tick(t0), Some(WARM_AFTER));
        let warm = ahead.tick(t0 + WARM_AFTER);
        assert_eq!(
            warm,
            vec![Step::Warm {
                origin: "https://a.test/".into(),
                connect: true
            }]
        );
        assert_eq!(
            ahead.next_tick(t0 + WARM_AFTER),
            Some(LOAD_AFTER - WARM_AFTER)
        );
        let load = ahead.tick(t0 + LOAD_AFTER);
        assert_eq!(load, vec![Step::Load("https://a.test/".into())]);
        let tab = TabId::new();
        ahead.started(tab, "https://a.test/".into(), t0 + LOAD_AFTER);
        assert!(ahead.tick(t0 + LOAD_AFTER + ms(10)).is_empty());
        assert_eq!(ahead.take("https://a.test/"), Some(tab));
        assert_eq!(ahead.loading.as_ref().map(|l| l.tab), None);
    }

    #[test]
    fn typing_past_a_match_drops_its_page_and_loads_one_at_a_time() {
        let t0 = Instant::now();
        let mut ahead = Ahead::default();
        ahead.aim(Some(sure("https://a.test/")), t0);
        ahead.tick(t0 + LOAD_AFTER);
        let a = TabId::new();
        ahead.started(a, "https://a.test/".into(), t0 + LOAD_AFTER);
        // The same page again keeps loading.
        let mut same = sure("https://a.test/");
        same.connect = true;
        assert!(ahead.aim(Some(same), t0 + ms(300)).is_empty());
        assert_eq!(ahead.loading.as_ref().map(|l| l.tab), Some(a));
        // Another drops it at once.
        let t1 = t0 + ms(400);
        assert_eq!(
            ahead.aim(Some(sure("https://b.test/")), t1),
            vec![Step::Drop(a)]
        );
        // A quick pass-through never loads.
        assert!(
            ahead
                .aim(Some(sure("https://c.test/")), t1 + ms(100))
                .is_empty()
        );
        let steps = ahead.tick(t1 + ms(200));
        assert!(steps.iter().all(|s| matches!(s, Step::Warm { .. })));
    }

    #[test]
    fn a_page_left_waiting_is_dropped_and_not_loaded_again() {
        let t0 = Instant::now();
        let mut ahead = Ahead::default();
        ahead.aim(Some(sure("https://a.test/")), t0);
        ahead.tick(t0 + LOAD_AFTER);
        let a = TabId::new();
        ahead.started(a, "https://a.test/".into(), t0 + LOAD_AFTER);
        assert_eq!(ahead.next_tick(t0 + LOAD_AFTER), Some(LOAD_TIMEOUT));
        let late = t0 + LOAD_AFTER + LOAD_TIMEOUT;
        assert_eq!(ahead.tick(late), vec![Step::Drop(a)]);
        assert!(ahead.tick(late + ms(500)).is_empty());
        assert_eq!(ahead.next_tick(late), None);
        assert_eq!(ahead.take("https://a.test/"), None);
    }

    #[test]
    fn a_site_warmed_lately_is_not_warmed_again() {
        let t0 = Instant::now();
        let mut ahead = Ahead::default();
        let mut only_warm = sure("https://a.test/");
        only_warm.load = false;
        ahead.aim(Some(only_warm.clone()), t0);
        assert_eq!(ahead.tick(t0 + WARM_AFTER).len(), 1);
        ahead.aim(None, t0 + ms(100));
        ahead.aim(Some(only_warm.clone()), t0 + ms(200));
        assert!(ahead.tick(t0 + ms(300)).is_empty());
        let later = t0 + WARM_AGAIN_AFTER + ms(400);
        ahead.aim(None, later);
        ahead.aim(Some(only_warm), later);
        assert_eq!(ahead.tick(later + WARM_AFTER).len(), 1);
    }

    #[test]
    fn a_refused_page_is_not_loaded_again_until_the_bar_closes() {
        let t0 = Instant::now();
        let mut ahead = Ahead::default();
        ahead.aim(Some(sure("https://a.test/")), t0);
        ahead.tick(t0 + LOAD_AFTER);
        let a = TabId::new();
        ahead.started(a, "https://a.test/".into(), t0 + LOAD_AFTER);
        assert!(!ahead.refuse(TabId::new()));
        assert!(ahead.refuse(a));
        assert_eq!(ahead.take("https://a.test/"), None);
        // Typing away and back does not load it again.
        let t1 = t0 + ms(400);
        ahead.aim(Some(sure("https://a.test/")), t1);
        let steps = ahead.tick(t1 + LOAD_AFTER);
        assert!(!steps.iter().any(|s| matches!(s, Step::Load(_))));
        assert_eq!(ahead.next_tick(t1 + LOAD_AFTER), None);
        // A new bar may.
        ahead.close();
        let t2 = t1 + ms(800);
        ahead.aim(Some(sure("https://a.test/")), t2);
        let steps = ahead.tick(t2 + LOAD_AFTER);
        assert!(steps.contains(&Step::Load("https://a.test/".into())));
    }

    #[test]
    fn closing_or_another_page_hands_back_the_page_to_drop() {
        let t0 = Instant::now();
        let mut ahead = Ahead::default();
        ahead.aim(Some(sure("https://a.test/")), t0);
        ahead.tick(t0 + LOAD_AFTER);
        let a = TabId::new();
        ahead.started(a, "https://a.test/".into(), t0 + LOAD_AFTER);
        assert_eq!(ahead.take("https://b.test/"), None);
        assert_eq!(ahead.close(), Some(a));
        assert_eq!(ahead.close(), None);
    }

    #[test]
    fn the_flag_picks_how_far_ahead_to_go() {
        assert_eq!(AheadMode::from_flag(Some("1")), AheadMode::Load);
        assert_eq!(AheadMode::from_flag(Some("on")), AheadMode::Load);
        assert_eq!(AheadMode::from_flag(Some("warm")), AheadMode::Warm);
        assert_eq!(AheadMode::from_flag(Some("lookup")), AheadMode::Lookup);
        assert_eq!(AheadMode::from_flag(Some("0")), AheadMode::Off);
        assert_eq!(AheadMode::from_flag(Some("off")), AheadMode::Off);
        assert_eq!(AheadMode::from_flag(None), AheadMode::Load);
        let t = || Some(sure("https://a.test/"));
        assert_eq!(AheadMode::Off.limit(t()), None);
        assert_eq!(AheadMode::Load.limit(t()), t());
        let warm = AheadMode::Warm.limit(t()).unwrap();
        assert!(warm.connect && !warm.load);
        let lookup = AheadMode::Lookup.limit(t()).unwrap();
        assert!(!lookup.connect && !lookup.load);
    }
}
