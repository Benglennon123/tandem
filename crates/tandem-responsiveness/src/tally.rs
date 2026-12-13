//! Everything measured over one stretch of time: what the recorder fills, what a
//! line of the daily file holds, and what the report sums.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::histogram::Histogram;
use crate::kind::{Action, Input, Shown};
use crate::load::{LoadTally, PageLoad};
use crate::served::{Served, ServedTally};
use crate::stack::{Frame, Place};
use crate::{INSTANT, SLOW_INPUT, inp};

/// Hangs kept with their details in one tally, the longest. More are only counted.
const KEEP_HANGS: usize = 50;

/// Interactions read from one page view. More are dropped.
pub const KEEP_INTERACTIONS: usize = 500;

/// One stretch of measurements.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    /// When it started, in seconds since the Unix epoch.
    pub from: u64,
    /// When it ended.
    pub to: u64,
    /// The app's process ID, so sessions can be told apart.
    #[serde(default)]
    pub pid: u32,
    /// Input events by kind.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<Input, InputTally>,
    /// Chrome actions by kind.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actions: BTreeMap<Action, ActionTally>,
    /// Main thread hangs.
    #[serde(default)]
    pub hangs: HangTally,
    /// Page interactions and long frames, by registrable domain.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pages: BTreeMap<String, PageTally>,
    /// Page loads and where their time went, by registrable domain.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub loads: BTreeMap<String, LoadTally>,
    /// Pages the human waited on, by how they were served. Never a site.
    #[serde(default, skip_serializing_if = "ServedTally::is_empty")]
    pub served: ServedTally,
}

/// One kind of input event.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputTally {
    /// From the event's timestamp to dispatch starting.
    pub lag: Histogram,
    /// Dispatch itself, the handler included.
    pub dispatch: Histogram,
    /// Events whose lag or dispatch passed [`SLOW_INPUT`].
    pub slow: u64,
}

/// One kind of chrome action.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionTally {
    /// From the input to the frame that showed it.
    pub to_frame: Histogram,
    /// Actions that showed no frame in time, such as in a hidden window.
    #[serde(default)]
    pub missed: u64,
    /// Actions that showed their frame within [`INSTANT`].
    #[serde(default)]
    pub instant: u64,
}

/// Main thread hangs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HangTally {
    /// How long each lasted.
    pub lengths: Histogram,
    /// How long each lasted while tandem was in front, the hangs the human felt.
    #[serde(default)]
    pub front: Histogram,
    /// How many sat in each place.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub places: BTreeMap<Place, u64>,
    /// The longest hangs, with what was running.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<Hang>,
}

/// One main thread hang.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hang {
    /// When it ended, in seconds since the Unix epoch.
    pub at: u64,
    /// How long the main thread did not answer, in milliseconds.
    pub ms: u64,
    /// The action or handler that was running, such as `tab switch` or `input key`.
    pub during: String,
    /// Whether tandem was in front when it stalled.
    #[serde(default)]
    pub shown: Shown,
    /// Where the main thread was, from a stack sample.
    #[serde(default)]
    pub place: Place,
    /// What to blame, such as a function of tandem's or an offset in Chromium.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub culprit: Option<String>,
    /// The sampled stack, innermost first, for hangs over the budget.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<Frame>,
}

impl HangTally {
    /// Keeps `hang` if it is among the longest.
    fn keep(&mut self, hang: &Hang) {
        if self.kept.len() < KEEP_HANGS {
            self.kept.push(hang.clone());
            return;
        }
        let shortest = self
            .kept
            .iter_mut()
            .min_by_key(|h| h.ms)
            .filter(|h| h.ms < hang.ms);
        if let Some(slot) = shortest {
            *slot = hang.clone();
        }
    }
}

/// One site's pages.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageTally {
    /// Page views that reported.
    pub views: u64,
    /// Each view's INP, for views with an interaction.
    pub inp: Histogram,
    /// The duration of every interaction Chromium reported, 16 ms and over.
    pub interactions: Histogram,
    /// Every interaction, reported or not.
    #[serde(default)]
    pub count: u64,
    /// Interactions under [`INSTANT`], reported or not.
    #[serde(default)]
    pub instant: u64,
    /// Animation frames over 50 ms.
    pub long_frames: u64,
    /// The longest of them.
    pub long_frame_max_ms: u64,
    /// Time the main thread of the page was blocked within long frames.
    pub blocking_ms: u64,
}

/// What one page view reports when it hides or goes away. A page that shows again
/// starts a new view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageView {
    /// Every interaction, reported or not.
    #[serde(default)]
    pub count: u32,
    /// The duration in milliseconds of each interaction Chromium reported, the
    /// longest event of each. Interactions under 16 ms are not reported.
    #[serde(default)]
    pub interactions: Vec<u32>,
    /// Animation frames over 50 ms.
    #[serde(default)]
    pub long_frames: u32,
    /// The longest, in milliseconds.
    #[serde(default)]
    pub long_frame_max_ms: u32,
    /// Blocking time within long frames, in milliseconds.
    #[serde(default)]
    pub blocking_ms: u32,
}

impl Tally {
    /// An empty tally starting at `from`.
    #[must_use]
    pub fn starting(from: u64, pid: u32) -> Tally {
        Tally {
            from,
            to: from,
            pid,
            ..Tally::default()
        }
    }

    /// Whether nothing was recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inputs.is_empty()
            && self.actions.is_empty()
            && self.hangs.lengths.is_empty()
            && self.pages.is_empty()
            && self.loads.is_empty()
            && self.served.is_empty()
    }

    /// Counts one input event.
    pub fn input(&mut self, kind: Input, lag: Duration, dispatch: Duration) {
        let t = self.inputs.entry(kind).or_default();
        t.lag.record(lag);
        t.dispatch.record(dispatch);
        if lag > SLOW_INPUT || dispatch > SLOW_INPUT {
            t.slow += 1;
        }
    }

    /// Counts one chrome action. `None` when it showed no frame.
    pub fn action(&mut self, action: Action, to_frame: Option<Duration>) {
        let t = self.actions.entry(action).or_default();
        match to_frame {
            Some(d) => {
                t.to_frame.record(d);
                t.instant += u64::from(d < INSTANT);
            }
            None => t.missed += 1,
        }
    }

    /// Counts one hang.
    pub fn hang(&mut self, hang: Hang) {
        let length = Duration::from_millis(hang.ms);
        self.hangs.lengths.record(length);
        if hang.shown == Shown::Front {
            self.hangs.front.record(length);
        }
        *self.hangs.places.entry(hang.place).or_default() += 1;
        self.hangs.keep(&hang);
    }

    /// Counts one page view on `site`.
    pub fn page(&mut self, site: &str, view: &PageView) {
        let t = self.pages.entry(site.to_owned()).or_default();
        t.views += 1;
        let kept = &view.interactions[..view.interactions.len().min(KEEP_INTERACTIONS)];
        if let Some(inp) = inp::inp(kept, view.count) {
            t.inp.record(Duration::from_millis(inp.into()));
        }
        t.long_frames += u64::from(view.long_frames);
        t.long_frame_max_ms = t.long_frame_max_ms.max(view.long_frame_max_ms.into());
        t.blocking_ms += u64::from(view.blocking_ms);
        for &ms in kept {
            let d = Duration::from_millis(ms.into());
            t.interactions.record(d);
            t.instant += u64::from(d < INSTANT);
        }
        // Interactions Chromium did not report were under 16 ms.
        let reported = u64::try_from(kept.len()).unwrap_or(u64::MAX);
        let unreported = u64::from(view.count).saturating_sub(reported);
        t.count += reported + unreported;
        t.instant += unreported;
    }

    /// Counts one page load on `site`.
    pub fn load(&mut self, site: &str, load: &PageLoad) {
        self.loads.entry(site.to_owned()).or_default().record(load);
    }

    /// Counts one page the human waited on, served by `served`, with the wait if
    /// known.
    pub fn served(&mut self, served: Served, wait: Option<Duration>) {
        self.served.record(served, wait);
    }

    /// Interactions timed to a frame, chrome actions and page interactions, and how
    /// many of them took under [`INSTANT`].
    #[must_use]
    pub fn interactions(&self) -> (u64, u64) {
        let actions = self.actions.values();
        let pages = self.pages.values();
        let all = actions.clone().map(|a| a.to_frame.count).sum::<u64>()
            + pages.clone().map(|p| p.count).sum::<u64>();
        let instant =
            actions.map(|a| a.instant).sum::<u64>() + pages.map(|p| p.instant).sum::<u64>();
        (all, instant)
    }

    /// Adds `other` into this one. The span grows to cover both.
    pub fn merge(&mut self, other: &Tally) {
        if self.is_empty() && self.from == 0 {
            self.from = other.from;
        }
        self.from = self.from.min(other.from);
        self.to = self.to.max(other.to);
        for (k, v) in &other.inputs {
            let t = self.inputs.entry(*k).or_default();
            t.lag.merge(&v.lag);
            t.dispatch.merge(&v.dispatch);
            t.slow += v.slow;
        }
        for (k, v) in &other.actions {
            let t = self.actions.entry(*k).or_default();
            t.to_frame.merge(&v.to_frame);
            t.missed += v.missed;
            t.instant += v.instant;
        }
        self.hangs.lengths.merge(&other.hangs.lengths);
        self.hangs.front.merge(&other.hangs.front);
        for (place, n) in &other.hangs.places {
            *self.hangs.places.entry(*place).or_default() += n;
        }
        for hang in &other.hangs.kept {
            self.hangs.keep(hang);
        }
        for (site, v) in &other.pages {
            let t = self.pages.entry(site.clone()).or_default();
            t.views += v.views;
            t.inp.merge(&v.inp);
            t.interactions.merge(&v.interactions);
            t.count += v.count;
            t.instant += v.instant;
            t.long_frames += v.long_frames;
            t.long_frame_max_ms = t.long_frame_max_ms.max(v.long_frame_max_ms);
            t.blocking_ms += v.blocking_ms;
        }
        for (site, v) in &other.loads {
            self.loads.entry(site.clone()).or_default().merge(v);
        }
        self.served.merge(&other.served);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn slow_inputs_are_counted_by_lag_or_dispatch() {
        let mut t = Tally::starting(100, 1);
        t.input(Input::Key, ms(1), ms(1));
        t.input(Input::Key, ms(9), ms(1));
        t.input(Input::Key, ms(1), ms(20));
        let key = &t.inputs[&Input::Key];
        assert_eq!(key.lag.count, 3);
        assert_eq!(key.slow, 2);
    }

    #[test]
    fn actions_count_toward_the_headline_and_misses_do_not() {
        let mut t = Tally::starting(100, 1);
        t.action(Action::TabSwitch, Some(ms(20)));
        t.action(Action::TabSwitch, Some(ms(70)));
        t.action(Action::TabSwitch, None);
        assert_eq!(t.actions[&Action::TabSwitch].missed, 1);
        assert_eq!(t.interactions(), (2, 1));
    }

    #[test]
    fn a_page_view_records_its_inp_and_each_interaction() {
        let mut t = Tally::starting(100, 1);
        let view = PageView {
            count: 5,
            interactions: vec![16, 40, 240],
            long_frames: 2,
            long_frame_max_ms: 130,
            blocking_ms: 90,
        };
        t.page("github.com", &view);
        t.page("github.com", &PageView::default());
        let page = &t.pages["github.com"];
        assert_eq!(page.views, 2);
        assert_eq!(page.inp.count, 1);
        assert_eq!(page.inp.max_us, 240_000);
        assert_eq!(page.interactions.count, 3);
        assert_eq!((page.long_frames, page.long_frame_max_ms), (2, 130));
        // Two unreported, under 16 ms, plus 16 and 40 under 50 ms.
        assert_eq!(t.interactions(), (5, 4));
    }

    #[test]
    fn merging_sums_everything_and_widens_the_span() {
        let mut a = Tally::starting(100, 1);
        a.to = 200;
        a.action(Action::NewTab, Some(ms(30)));
        let mut b = Tally::starting(300, 1);
        b.to = 400;
        b.action(Action::NewTab, Some(ms(40)));
        b.hang(Hang {
            at: 350,
            ms: 180,
            during: "render".into(),
            shown: Shown::Front,
            place: Place::Tandem,
            ..Hang::default()
        });
        let mut sum = Tally::default();
        sum.merge(&a);
        sum.merge(&b);
        assert_eq!((sum.from, sum.to), (100, 400));
        assert_eq!(sum.actions[&Action::NewTab].to_frame.count, 2);
        assert_eq!(sum.hangs.lengths.count, 1);
        assert_eq!(sum.hangs.front.count, 1);
        assert_eq!(sum.hangs.places[&Place::Tandem], 1);
        assert_eq!(sum.interactions(), (2, 2));
    }

    #[test]
    fn the_longest_hangs_are_kept_and_all_are_counted() {
        let mut t = Tally::starting(100, 1);
        for ms in 101..=(101 + KEEP_HANGS as u64 + 9) {
            t.hang(Hang {
                ms,
                shown: Shown::Behind,
                ..Hang::default()
            });
        }
        assert_eq!(t.hangs.lengths.count, KEEP_HANGS as u64 + 10);
        assert_eq!(t.hangs.front.count, 0);
        assert_eq!(t.hangs.places[&Place::Unsampled], KEEP_HANGS as u64 + 10);
        assert_eq!(t.hangs.kept.len(), KEEP_HANGS);
        assert_eq!(t.hangs.kept.iter().map(|h| h.ms).min(), Some(111));
    }

    #[test]
    fn a_hang_line_from_before_samples_still_reads() -> Result<(), serde_json::Error> {
        let old = r#"{"lengths":{"count":1,"max_us":150000,"sum_us":150000,"buckets":{}},"kept":[{"at":1,"ms":150,"during":"other"}]}"#;
        let hangs: HangTally = serde_json::from_str(old)?;
        assert_eq!(hangs.kept[0].shown, Shown::Unknown);
        assert_eq!(hangs.kept[0].place, Place::Unsampled);
        Ok(())
    }

    #[test]
    fn a_tally_round_trips_through_json() -> Result<(), serde_json::Error> {
        let mut t = Tally::starting(100, 7);
        t.input(Input::Click, ms(1), ms(2));
        t.page("bbc.co.uk", &PageView::default());
        t.load("bbc.co.uk", &PageLoad::default());
        t.served(Served::AheadHover, Some(ms(0)));
        t.served(Served::Frame, None);
        let back: Tally = serde_json::from_str(&serde_json::to_string(&t)?)?;
        assert_eq!(back, t);
        Ok(())
    }
}
