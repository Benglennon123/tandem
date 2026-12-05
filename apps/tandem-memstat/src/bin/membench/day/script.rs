//! A day of browsing, written as the script tandem's day benchmark runs.
//!
//! The day follows how people use tabs: a handful open in the morning, more through
//! the day, most switches going back to the last few tabs and some to tabs left
//! hours ago, reading a few pages deep in one tab and going back one to four pages,
//! now and then closing old tabs, and breaks of a few minutes to an hour. Every
//! choice comes from a seed, so the same seed gives the same day, and every variant
//! in a run gets the same one. Times are day time. tandem speeds them up.
//!
//! The script format is in `apps/tandem-shell/src/chrome/bench_day.rs`.

use std::fmt::Write as _;
use std::time::Duration;

/// Most tabs open at once.
const MAX_TABS: usize = 25;
/// Tabs opened in the first hour.
const MORNING_TABS: usize = 8;
/// Long breaks, such as lunch or a meeting, in a day.
const LONG_BREAKS: usize = 2;

/// A day's script and what it holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Day {
    /// The script, one step a line.
    pub(crate) script: String,
    /// The day's length, in day time.
    pub(crate) length: Duration,
    /// Tabs opened, the launch tab included.
    pub(crate) opened: usize,
    /// Switches to a tab shown before.
    pub(crate) switches: usize,
    /// Back steps.
    pub(crate) backs: usize,
}

/// A small seeded generator, SplitMix64. Good enough to pick a day.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n`. Zero when `n` is.
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }

    /// Seconds between `lo` and `hi`.
    fn secs(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }

    /// True with `percent` in a hundred.
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// The day being written.
struct Writer {
    script: String,
    at: u64,
    /// Open tabs by script number, most recently shown last.
    recent: Vec<usize>,
    /// Pages each open tab has gone through, by script number, for going back.
    depth: Vec<usize>,
    opened: usize,
    switches: usize,
    backs: usize,
    /// Pages a tab has loaded, so each `go` gets a URL of its own.
    loads: usize,
}

impl Writer {
    fn line(&mut self, line: impl AsRef<str>) {
        let _ = writeln!(self.script, "{}", line.as_ref());
    }

    fn wait(&mut self, secs: u64) {
        self.at += secs;
        self.line(format!("wait {secs}"));
    }

    fn front(&self) -> Option<usize> {
        self.recent.last().copied()
    }

    fn open(&mut self, url: &str) {
        self.opened += 1;
        let n = self.opened;
        self.line(format!("open {url}"));
        self.recent.push(n);
        self.depth.resize(n + 1, 0);
    }

    fn show(&mut self, n: usize) {
        self.recent.retain(|&t| t != n);
        self.recent.push(n);
        self.switches += 1;
        self.line(format!("show {n}"));
    }
}

/// Writes a day of `hours` over `pages`, the first of which is the launch tab.
/// With `squeeze`, pretends warning memory pressure for that long from the day's
/// middle.
pub(crate) fn generate(pages: &[String], hours: f64, seed: u64, squeeze: Duration) -> Day {
    let mut rng = Rng(seed);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Hours, clamped.
    let end = (hours.max(0.0) * 3600.0) as u64;
    let mut w = Writer {
        script: format!("# A day of {hours} hours, seed {seed}.\n"),
        at: 0,
        recent: vec![1],
        depth: vec![0, 0],
        opened: 1,
        switches: 0,
        backs: 0,
        loads: 0,
    };
    let mut next_page = 1;
    let mut long_breaks = 0;
    let squeeze_at = (end / 2, end / 2 + squeeze.as_secs());
    let mut squeezed = (false, false);
    while w.at < end {
        if !squeeze.is_zero() && !squeezed.0 && w.at >= squeeze_at.0 {
            w.line("pressure warn");
            squeezed.0 = true;
        }
        if squeezed.0 && !squeezed.1 && w.at >= squeeze_at.1 {
            w.line("pressure normal");
            squeezed.1 = true;
        }
        let open = w.recent.len();
        let morning = w.at < 3600 && w.opened < MORNING_TABS;
        let roll = rng.below(100);
        if morning || (roll < 12 && open < MAX_TABS && next_page < pages.len()) {
            w.open(&pages[next_page]);
            next_page += 1;
            let dwell = rng.secs(60, 240);
            w.wait(dwell);
        } else if roll < 55 && open > 1 {
            // Most switches go back to a recent tab, some to one left long ago.
            let rank = zipf(&mut rng, open - 1);
            let n = w.recent[open - 2 - rank];
            w.show(n);
            let dwell = rng.secs(30, 360);
            w.wait(dwell);
        } else if roll < 78 {
            browse(&mut w, &mut rng, pages);
        } else if roll < 82 && open > MORNING_TABS {
            // Closing a tab brings it to the front first, so show the tab that
            // was in front again after.
            let oldest = w.recent.remove(0);
            w.line(format!("close {oldest}"));
            if let Some(front) = w.front() {
                w.show(front);
            }
            w.wait(5);
        } else if roll < 97 || long_breaks >= LONG_BREAKS {
            let pause = rng.secs(300, 900);
            w.wait(pause);
        } else {
            long_breaks += 1;
            let pause = rng.secs(1800, 3600);
            w.wait(pause);
        }
    }
    if squeezed.0 && !squeezed.1 {
        w.line("pressure normal");
    }
    Day {
        length: Duration::from_secs(w.at),
        opened: w.opened,
        switches: w.switches,
        backs: w.backs,
        script: w.script,
    }
}

/// A rank from 0, the most recent, to `n - 1`, falling off as one over the rank.
fn zipf(rng: &mut Rng, n: usize) -> usize {
    let weights: Vec<f64> = (1..=n).map(|k| 1.0 / k as f64).collect();
    let total: f64 = weights.iter().sum();
    #[allow(clippy::cast_precision_loss)] // A uniform draw.
    let mut pick = (rng.next() % 1_000_000) as f64 / 1_000_000.0 * total;
    for (rank, weight) in weights.iter().enumerate() {
        if pick < *weight {
            return rank;
        }
        pick -= weight;
    }
    n - 1
}

/// Reads one to three pages on, in the front tab's site, then often goes back
/// one to four pages.
fn browse(w: &mut Writer, rng: &mut Rng, pages: &[String]) {
    let Some(front) = w.front() else {
        return;
    };
    let base = pages
        .get(front - 1)
        .or(pages.first())
        .cloned()
        .unwrap_or_default();
    let on = 1 + rng.below(3);
    for _ in 0..on {
        w.loads += 1;
        let sep = if base.contains('?') { '&' } else { '?' };
        w.line(format!("go {base}{sep}page={}", w.loads));
        w.depth[front] += 1;
        let dwell = rng.secs(20, 120);
        w.wait(dwell);
    }
    if !rng.chance(70) {
        return;
    }
    let want = match rng.below(100) {
        0..50 => 1,
        50..75 => 2,
        75..90 => 3,
        _ => 4,
    };
    let steps = want.min(w.depth[front]);
    for _ in 0..steps {
        w.line("back");
        w.depth[front] -= 1;
        w.backs += 1;
        let dwell = rng.secs(10, 60);
        w.wait(dwell);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages() -> Vec<String> {
        (1..=60)
            .map(|n| format!("http://s{n}.localhost:1/a.html?seed={n}"))
            .collect()
    }

    #[test]
    fn a_seed_gives_the_same_day() {
        let a = generate(&pages(), 6.0, 7, Duration::ZERO);
        let b = generate(&pages(), 6.0, 7, Duration::ZERO);
        let c = generate(&pages(), 6.0, 8, Duration::ZERO);
        assert_eq!(a, b);
        assert_ne!(a.script, c.script);
    }

    #[test]
    fn a_day_switches_revisits_and_goes_back() {
        let day = generate(&pages(), 6.0, 1, Duration::ZERO);
        assert!(day.length >= Duration::from_secs(6 * 3600));
        assert!(day.length < Duration::from_secs(8 * 3600));
        assert!(
            day.opened > MORNING_TABS && day.opened <= 61,
            "{}",
            day.opened
        );
        assert!(day.switches > 20, "{}", day.switches);
        assert!(day.backs > 5, "{}", day.backs);
        for line in day.script.lines().filter(|l| !l.starts_with('#')) {
            let word = line.split(' ').next().unwrap_or("");
            assert!(
                ["wait", "open", "show", "go", "back", "close"].contains(&word),
                "{line}"
            );
        }
    }

    #[test]
    fn going_back_never_passes_the_first_page() {
        let day = generate(&pages(), 8.0, 3, Duration::ZERO);
        // Replay the script's history per tab.
        let mut depth = vec![0usize; 128];
        let mut front = 1;
        let mut recent = vec![1];
        let mut opened = 1;
        for line in day.script.lines() {
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            match word {
                "open" => {
                    opened += 1;
                    front = opened;
                    recent.push(front);
                }
                "show" => front = rest.parse().unwrap_or(front),
                "go" => depth[front] += 1,
                "back" => {
                    assert!(depth[front] > 0, "went back past the first page");
                    depth[front] -= 1;
                }
                _ => {}
            }
        }
    }

    #[test]
    fn a_squeeze_turns_pressure_on_then_off() {
        let day = generate(&pages(), 4.0, 2, Duration::from_secs(1800));
        let on = day.script.find("pressure warn");
        let off = day.script.find("pressure normal");
        assert!(on.is_some() && off > on);
    }

    #[test]
    fn zipf_favours_recent_tabs() {
        let mut rng = Rng(5);
        let mut counts = [0; 10];
        for _ in 0..5000 {
            counts[zipf(&mut rng, 10)] += 1;
        }
        assert!(counts[0] > counts[1] && counts[1] > counts[5] && counts[5] > 0);
    }
}
