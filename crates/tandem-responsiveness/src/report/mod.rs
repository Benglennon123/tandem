//! Sums tallies into what `just responsiveness` and the benchmark print: a
//! headline, percentiles per input kind and per action, hangs with where they
//! sat and what to blame, and page INP by site.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

mod hangs;
mod loads;
mod served;

pub use hangs::{CulpritRow, HangRow};
pub use loads::{LoadRow, LoadSiteRow, PhaseRow};
pub use served::{ServedRow, ServedSourceRow};

use crate::histogram::Histogram;
use crate::kind::{Action, Input};
use crate::tally::Tally;
use crate::{ACTION_BUDGET, HANG_BUDGET, INP_BUDGET, INSTANT, SLOW_INPUT, micros};

/// A summary of any number of tallies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// Hours the tallies cover, the app running.
    pub hours: f64,
    /// Interactions timed to a frame, chrome and page alike.
    pub interactions: u64,
    /// The share of them under 50 ms, from 0 to 1. None with no interactions.
    pub instant_share: Option<f64>,
    /// One row per input kind seen.
    pub inputs: Vec<InputRow>,
    /// One row per chrome action seen.
    pub actions: Vec<ActionRow>,
    /// Main thread hangs.
    pub hangs: HangRow,
    /// Page loads and where their time went.
    #[serde(default)]
    pub loads: LoadRow,
    /// Pages the human waited on, by how they were served.
    #[serde(default)]
    pub served: ServedRow,
    /// Sites with page views, slowest INP first.
    pub pages: Vec<SiteRow>,
}

/// Percentiles of one histogram, in milliseconds to a tenth.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    /// Median.
    pub p50: f64,
    /// 95th percentile.
    pub p95: f64,
    /// Largest.
    pub max: f64,
}

impl Spread {
    fn of(h: &Histogram) -> Spread {
        Spread {
            p50: tenths(h.percentile_us(50)),
            p95: tenths(h.percentile_us(95)),
            max: tenths(h.max_us),
        }
    }
}

/// One kind of input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputRow {
    /// The kind.
    pub kind: Input,
    /// Events.
    pub events: u64,
    /// From the event's timestamp to dispatch.
    pub lag_ms: Spread,
    /// Dispatch itself.
    pub dispatch_ms: Spread,
    /// Events over one 120 Hz frame in lag or dispatch.
    pub slow: u64,
}

/// One chrome action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionRow {
    /// The action.
    pub action: Action,
    /// Times it showed a frame.
    pub count: u64,
    /// From the input to that frame.
    pub to_frame_ms: Spread,
    /// Times it showed no frame.
    pub missed: u64,
}

/// One site's pages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteRow {
    /// The registrable domain.
    pub site: String,
    /// Page views that reported.
    pub views: u64,
    /// Views with an interaction.
    pub views_with_inp: u64,
    /// The 75th percentile of the views' INP, as Chrome's field data reports it.
    pub inp_p75_ms: u64,
    /// The worst view's INP.
    pub inp_max_ms: u64,
    /// Interactions.
    pub interactions: u64,
    /// Animation frames over 50 ms.
    pub long_frames: u64,
    /// The longest one.
    pub long_frame_max_ms: u64,
}

/// One target missed, for the report and the benchmark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Miss {
    /// What missed, such as `tab_switch p95`.
    pub what: String,
    /// Its value in milliseconds.
    pub ms: u64,
    /// The target.
    pub budget_ms: u64,
}

fn tenths(us: u64) -> f64 {
    // Durations are far below f64's exact integer range.
    #[allow(clippy::cast_precision_loss)]
    let ms = us as f64 / 1000.0;
    (ms * 10.0).round() / 10.0
}

/// Sums `tallies` into one summary.
#[must_use]
pub fn summarize(tallies: &[Tally]) -> Summary {
    let mut all = Tally::default();
    let mut seconds = 0;
    for t in tallies {
        all.merge(t);
        seconds += t.to.saturating_sub(t.from);
    }
    #[allow(clippy::cast_precision_loss)]
    let hours = seconds as f64 / 3600.0;
    let inputs = Input::ALL
        .iter()
        .filter_map(|k| all.inputs.get(k).map(|t| (k, t)))
        .map(|(&kind, t)| InputRow {
            kind,
            events: t.lag.count,
            lag_ms: Spread::of(&t.lag),
            dispatch_ms: Spread::of(&t.dispatch),
            slow: t.slow,
        })
        .collect();
    let actions = Action::ALL
        .iter()
        .filter_map(|a| all.actions.get(a).map(|t| (a, t)))
        .map(|(&action, t)| ActionRow {
            action,
            count: t.to_frame.count,
            to_frame_ms: Spread::of(&t.to_frame),
            missed: t.missed,
        })
        .collect();
    let hangs = HangRow::of(&all.hangs, hours);
    let loads = LoadRow::of(&all.loads);
    let served = ServedRow::of(&all.served);
    let mut pages: Vec<SiteRow> = all
        .pages
        .iter()
        .map(|(site, t)| SiteRow {
            site: site.clone(),
            views: t.views,
            views_with_inp: t.inp.count,
            inp_p75_ms: t.inp.percentile_ms(75),
            inp_max_ms: t.inp.max_us / 1000,
            interactions: t.interactions.count,
            long_frames: t.long_frames,
            long_frame_max_ms: t.long_frame_max_ms,
        })
        .collect();
    pages.sort_by(|a, b| {
        b.inp_p75_ms
            .cmp(&a.inp_p75_ms)
            .then_with(|| a.site.cmp(&b.site))
    });
    let (interactions, instant) = all.interactions();
    #[allow(clippy::cast_precision_loss)]
    let instant_share = (interactions > 0).then(|| instant as f64 / interactions as f64);
    Summary {
        hours: (hours * 100.0).round() / 100.0,
        interactions,
        instant_share,
        inputs,
        actions,
        hangs,
        loads,
        served,
        pages,
    }
}

impl Summary {
    /// The targets this summary misses: input lag p95 over one 120 Hz frame, an
    /// action's p95 over 50 ms, a site's INP p75 over 200 ms, any hang over 250 ms.
    #[must_use]
    pub fn misses(&self) -> Vec<Miss> {
        let mut misses = Vec::new();
        let mut check = |what: String, value_us: u64, budget: std::time::Duration| {
            if value_us > micros(budget) {
                misses.push(Miss {
                    what,
                    ms: value_us.div_ceil(1000),
                    budget_ms: micros(budget).div_ceil(1000),
                });
            }
        };
        for row in &self.inputs {
            check(
                format!("{} lag p95", row.kind.name()),
                ms_to_us(row.lag_ms.p95),
                SLOW_INPUT,
            );
        }
        for row in &self.actions {
            check(
                format!("{} p95", row.action.name()),
                ms_to_us(row.to_frame_ms.p95),
                ACTION_BUDGET,
            );
        }
        for row in &self.pages {
            check(
                format!("{} inp p75", row.site),
                row.inp_p75_ms * 1000,
                INP_BUDGET,
            );
        }
        check(
            "longest hang".to_owned(),
            self.hangs.max_ms * 1000,
            HANG_BUDGET,
        );
        misses
    }

    /// The summary as text for a terminal.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        let share = self.instant_share.map_or_else(
            || "no interactions".to_owned(),
            |s| format!("{:.1}%", s * 100.0),
        );
        let _ = writeln!(
            out,
            "{share} of {} interactions under {} ms, over {:.2} hours",
            self.interactions,
            micros(INSTANT) / 1000,
            self.hours
        );
        if !self.inputs.is_empty() {
            let _ = writeln!(
                out,
                "\ninput      events  lag p50/p95/max ms      dispatch p50/p95/max ms  slow"
            );
            for r in &self.inputs {
                let _ = writeln!(
                    out,
                    "{:<10} {:>6}  {:<22}  {:<23}  {}",
                    r.kind.name(),
                    r.events,
                    spread(r.lag_ms),
                    spread(r.dispatch_ms),
                    r.slow
                );
            }
        }
        if !self.actions.is_empty() {
            let _ = writeln!(
                out,
                "\naction            count  to frame p50/p95/max ms  missed"
            );
            for r in &self.actions {
                let _ = writeln!(
                    out,
                    "{:<17} {:>5}  {:<24}  {}",
                    r.action.name(),
                    r.count,
                    spread(r.to_frame_ms),
                    r.missed
                );
            }
        }
        self.hangs.render(&mut out);
        self.loads.render(&mut out);
        self.served.render(&mut out);
        if !self.pages.is_empty() {
            let _ = writeln!(
                out,
                "\nsite                          views  inp p75  inp max  interactions  long frames"
            );
            for r in &self.pages {
                let _ = writeln!(
                    out,
                    "{:<29} {:>5}  {:>7}  {:>7}  {:>12}  {:>11}",
                    r.site, r.views, r.inp_p75_ms, r.inp_max_ms, r.interactions, r.long_frames
                );
            }
        }
        let misses = self.misses();
        if misses.is_empty() {
            let _ = writeln!(out, "\nevery target met");
        } else {
            let _ = writeln!(out, "\nmissed targets:");
            for m in misses {
                let _ = writeln!(out, "  {}: {} ms, target {} ms", m.what, m.ms, m.budget_ms);
            }
        }
        out
    }
}

fn ms_to_us(ms: f64) -> u64 {
    // Milliseconds to a tenth, far inside u64.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let us = (ms * 1000.0).round().max(0.0) as u64;
    us
}

fn spread(s: Spread) -> String {
    format!("{} / {} / {}", s.p50, s.p95, s.max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Shown;
    use crate::stack::{Frame, Place};
    use crate::tally::{Hang, PageView};
    use std::time::Duration;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn sample() -> Tally {
        let mut t = Tally::starting(0, 1);
        t.to = 1800;
        for n in 1..=20 {
            t.input(Input::Key, Duration::from_micros(n * 100), ms(1));
            t.action(Action::TabSwitch, Some(ms(10 + n)));
        }
        t.action(Action::CommandBarOpen, Some(ms(90)));
        t.hang(Hang {
            at: 10,
            ms: 300,
            during: "tab switch".into(),
            shown: Shown::Front,
            place: Place::Tandem,
            culprit: Some("tandem_ui_mac::mac::controller::State::render".into()),
            stack: vec![Frame {
                image: "tandem".into(),
                offset: 0x40,
                symbol: Some("tandem_ui_mac::mac::controller::State::render".into()),
            }],
        });
        t.hang(Hang {
            at: 11,
            ms: 120,
            during: "other".into(),
            shown: Shown::Hidden,
            place: Place::Waiting,
            ..Hang::default()
        });
        t.page(
            "github.com",
            &PageView {
                count: 2,
                interactions: vec![40, 260],
                ..PageView::default()
            },
        );
        t
    }

    #[test]
    fn the_summary_has_a_row_per_kind_and_the_headline() {
        let s = summarize(&[sample()]);
        assert!((s.hours - 0.5).abs() < f64::EPSILON);
        assert_eq!(s.inputs.len(), 1);
        assert_eq!(s.inputs[0].events, 20);
        assert_eq!(s.actions.len(), 2);
        assert_eq!(s.actions[0].action, Action::TabSwitch);
        assert_eq!(s.actions[0].to_frame_ms.max, 30.0);
        // 20 tab switches under 50 ms, the command bar and one page interaction over.
        assert_eq!(s.interactions, 23);
        let share = s.instant_share.unwrap_or_default();
        assert!((share - 21.0 / 23.0).abs() < 1e-9);
        assert_eq!(s.hangs.count, 2);
        assert!((s.hangs.per_hour - 4.0).abs() < f64::EPSILON);
        assert_eq!(s.hangs.during[0], ("other".to_owned(), 1));
        assert_eq!((s.hangs.front, s.hangs.front_max_ms), (1, 300));
        assert_eq!(
            s.hangs.places,
            vec![(Place::Waiting, 1), (Place::Tandem, 1)]
        );
        assert_eq!(s.pages[0].site, "github.com");
        assert!(s.pages[0].inp_p75_ms >= 250);
    }

    #[test]
    fn felt_hangs_are_blamed_and_the_longest_shows_its_stack() {
        let s = summarize(&[sample()]);
        // The hidden wait is not felt, so it is not blamed.
        assert_eq!(s.hangs.culprits.len(), 1);
        let row = &s.hangs.culprits[0];
        assert_eq!(row.culprit, "tandem_ui_mac::mac::controller::State::render");
        assert_eq!((row.count, row.total_ms, row.max_ms), (1, 300, 300));
        let text = s.render();
        assert!(text.contains("1 in front, longest 300 ms"), "{text}");
        assert!(text.contains("where: 1 waiting, 1 tandem"), "{text}");
        assert!(text.contains("longest felt hang, 300 ms"), "{text}");
    }

    #[test]
    fn misses_name_each_target_over_budget() {
        let s = summarize(&[sample()]);
        let names: Vec<String> = s.misses().into_iter().map(|m| m.what).collect();
        assert!(names.contains(&"command_bar_open p95".to_owned()));
        assert!(names.contains(&"github.com inp p75".to_owned()));
        assert!(names.contains(&"longest hang".to_owned()));
        assert!(!names.iter().any(|n| n.starts_with("tab_switch")));
        assert!(!names.iter().any(|n| n.starts_with("key")));
    }

    #[test]
    fn nothing_summarizes_to_an_empty_report() {
        let s = summarize(&[]);
        assert_eq!(s.interactions, 0);
        assert_eq!(s.instant_share, None);
        assert!(s.misses().is_empty());
        assert!(s.render().contains("no interactions"));
    }
}
