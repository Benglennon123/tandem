//! Memory saved next to what it cost: reloads caused, the wait, and whether the Mac
//! itself was ever short of memory.
//!
//! Built from the [`Note`]s and samples in the history files. `just mem-history`
//! prints it, and the day benchmark prints it for each variant.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::relief::ReliefRow;
use super::{Note, Reason};
use crate::Pressure;
use crate::history::Sample;

const HOUR: u64 = 3600;

/// The 50th and 90th percentile and the maximum of some waits, in milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Waits {
    /// How many.
    pub count: usize,
    /// The median.
    pub p50: u64,
    /// The 90th percentile.
    pub p90: u64,
    /// The longest.
    pub max: u64,
}

impl Waits {
    /// The waits in `values`.
    #[must_use]
    pub fn of(mut values: Vec<u64>) -> Waits {
        values.sort_unstable();
        let at = |q: usize| {
            values
                .get((values.len() * q).div_ceil(100).saturating_sub(1))
                .copied()
                .unwrap_or(0)
        };
        Waits {
            count: values.len(),
            p50: at(50),
            p90: at(90),
            max: values.last().copied().unwrap_or(0),
        }
    }
}

/// One unload reason's savings and cost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReasonRow {
    /// Tabs unloaded.
    pub unloads: u64,
    /// Megabytes their unloads freed.
    pub freed_mb: i64,
    /// Times the human came back to one and it loaded again.
    pub returns: u64,
    /// The wait on each return, until the load ended.
    pub wait: Waits,
    /// The wait on each return, until the page committed.
    pub commit: Waits,
    /// Median minutes a tab was off screen before the human came back.
    pub away_min: u64,
}

impl ReasonRow {
    /// Unloads nobody came back to in the span: savings that cost nothing. A tab
    /// that unloads twice and comes back once counts once each way.
    #[must_use]
    pub fn never_back(&self) -> u64 {
        self.unloads.saturating_sub(self.returns)
    }
}

/// The whole Mac's memory over the samples that read it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MacRow {
    /// Samples that read the Mac.
    pub samples: usize,
    /// Of those, under warning pressure.
    pub warn: usize,
    /// Of those, under critical pressure.
    pub critical: usize,
    /// The lowest share of memory the kernel counted as free.
    pub free_min: Option<u8>,
    /// The most swap in use, in megabytes.
    pub swap_max_mb: u64,
    /// Megabytes swapped out between samples, summed over each session.
    pub swapped_out_mb: u64,
    /// Median and most memory compressed, in megabytes.
    pub compressed_mb: (u64, u64),
    /// Physical memory, in megabytes.
    pub ram_mb: u64,
    /// tandem's median total while the Mac was under pressure, in megabytes.
    pub tandem_under_pressure_mb: Option<u64>,
}

/// What memory savings cost over a span of history.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Feel {
    /// Each reason, by [`Reason::index`].
    pub reasons: [ReasonRow; Reason::COUNT],
    /// Tab switches to a tab shown before.
    pub switches: u64,
    /// Hours the browser ran, from its samples.
    pub hours: f64,
    /// Clock hours in which the human switched tabs at least once.
    pub active_hours: u64,
    /// Back and forward steps.
    pub steps: u64,
    /// The wait on each step the back/forward cache missed.
    pub step_misses: Waits,
    /// Cache reliefs, by [`super::Relief::index`].
    pub reliefs: [ReliefRow; 2],
    /// The Mac's memory.
    pub mac: MacRow,
}

impl Feel {
    /// Sums up `notes` and `samples` of one browser.
    #[must_use]
    pub fn of(samples: &[&Sample], notes: &[&Note]) -> Feel {
        let mut feel = Feel::default();
        let mut waits: [Vec<u64>; Reason::COUNT] = Default::default();
        let mut commits: [Vec<u64>; Reason::COUNT] = Default::default();
        let mut away: [Vec<u64>; Reason::COUNT] = Default::default();
        let mut misses = Vec::new();
        for note in notes {
            match **note {
                Note::Unload {
                    reason,
                    tabs,
                    freed_mb,
                    ..
                } => {
                    let row = &mut feel.reasons[reason.index()];
                    row.unloads += tabs;
                    row.freed_mb += freed_mb;
                }
                Note::Return {
                    reason,
                    away_s,
                    commit_ms,
                    done_ms,
                    ..
                } => {
                    let i = reason.index();
                    feel.reasons[i].returns += 1;
                    waits[i].push(done_ms);
                    commits[i].extend(commit_ms);
                    away[i].push(away_s / 60);
                }
                Note::Step {
                    cached, done_ms, ..
                } => {
                    feel.steps += 1;
                    if !cached {
                        misses.push(done_ms);
                    }
                }
                Note::Relief { .. } => {}
            }
        }
        feel.reliefs = ReliefRow::of(notes);
        for reason in Reason::ALL {
            let i = reason.index();
            let row = &mut feel.reasons[i];
            row.wait = Waits::of(std::mem::take(&mut waits[i]));
            row.commit = Waits::of(std::mem::take(&mut commits[i]));
            row.away_min = Waits::of(std::mem::take(&mut away[i])).p50;
        }
        feel.step_misses = Waits::of(misses);
        feel.use_of(samples);
        feel.mac = mac(samples);
        feel
    }

    /// Hours run, switches and active hours, from each session's samples.
    fn use_of(&mut self, samples: &[&Sample]) {
        let mut seconds = 0;
        let mut active = BTreeSet::new();
        for session in sessions(samples) {
            let (Some(first), Some(last)) = (session.first(), session.last()) else {
                continue;
            };
            seconds += last.at - first.at;
            let mut before = 0;
            for sample in &session {
                let switches = sample.tabs.map_or(0, |t| t.switches);
                if switches > before {
                    active.insert(sample.at / HOUR);
                }
                before = before.max(switches);
            }
            self.switches += before;
        }
        #[allow(clippy::cast_precision_loss)] // Seconds in a span of days.
        let hours = seconds as f64 / HOUR as f64;
        self.hours = hours;
        self.active_hours = active.len() as u64;
    }

    /// Returns of every reason.
    #[must_use]
    pub fn returns(&self) -> u64 {
        self.reasons.iter().map(|r| r.returns).sum()
    }

    /// The text `just mem-history` prints, indented two spaces.
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "\n  what memory savings cost");
        let _ = writeln!(
            out,
            "  {:<9} {:>7} {:>9} {:>5} {:>6} {:>8} {:>8} {:>8} {:>9}",
            "", "unloads", "freed", "back", "never", "commit", "wait", "p90", "away"
        );
        for reason in Reason::ALL {
            let r = &self.reasons[reason.index()];
            let _ = writeln!(
                out,
                "  {:<9} {:>7} {:>6} MB {:>5} {:>6} {:>8} {:>8} {:>8} {:>5} min",
                reason.label(),
                r.unloads,
                r.freed_mb,
                r.returns,
                r.never_back(),
                wait(r.commit.p50, r.commit.count),
                wait(r.wait.p50, r.wait.count),
                wait(r.wait.p90, r.wait.count),
                r.away_min,
            );
        }
        let returns = self.returns();
        let per_hour = |n: u64, hours: f64| {
            #[allow(clippy::cast_precision_loss)] // Counts in a span of days.
            let n = n as f64;
            if hours > 0.0 { n / hours } else { 0.0 }
        };
        #[allow(clippy::cast_precision_loss)] // Hours in a span of days.
        let active = self.active_hours as f64;
        let _ = writeln!(
            out,
            "  {returns} reload{} in {:.1} hours run, {:.2} an hour, {:.2} an active hour ({} hours with a tab switch).",
            if returns == 1 { "" } else { "s" },
            self.hours,
            per_hour(returns, self.hours),
            per_hour(returns, active),
            self.active_hours,
        );
        if self.switches > 0 {
            #[allow(clippy::cast_precision_loss)] // Counts in a span of days.
            let share = 100.0 * returns as f64 / self.switches as f64;
            let _ = writeln!(
                out,
                "  {share:.1}% of {} tab switches came back to an unloaded tab.",
                self.switches
            );
        }
        if self.steps > 0 {
            let m = self.step_misses;
            #[allow(clippy::cast_precision_loss)] // Counts in a span of days.
            let share = 100.0 * m.count as f64 / self.steps as f64;
            let _ = writeln!(
                out,
                "  back and forward: {} steps, {} loaded again ({share:.0}%), wait {} at the median, {} at p90.",
                self.steps,
                m.count,
                wait(m.p50, m.count),
                wait(m.p90, m.count),
            );
        }
        out.push_str(&ReliefRow::text(&self.reliefs));
        self.mac_text(&mut out);
        out
    }

    fn mac_text(&self, out: &mut String) {
        let m = &self.mac;
        if m.samples == 0 {
            return;
        }
        #[allow(clippy::cast_precision_loss)] // Sample counts.
        let pct = |n: usize| 100.0 * n as f64 / m.samples as f64;
        let _ = writeln!(out, "\n  the Mac, {} GB of memory", m.ram_mb / 1024);
        let free = m
            .free_min
            .map_or_else(|| "-".to_owned(), |f| format!("{f}%"));
        let _ = writeln!(
            out,
            "  pressure: warning {:.1}% of minutes, critical {:.1}%. Least free: {free}.",
            pct(m.warn),
            pct(m.critical),
        );
        let _ = writeln!(
            out,
            "  swap: {} MB in use at most, {} MB swapped out. Compressed: {} MB median, {} MB at most.",
            m.swap_max_mb, m.swapped_out_mb, m.compressed_mb.0, m.compressed_mb.1,
        );
        if let Some(mb) = m.tandem_under_pressure_mb {
            let _ = writeln!(
                out,
                "  tandem under pressure: {mb} MB at the median, {:.0}% of memory.",
                if m.ram_mb > 0 {
                    #[allow(clippy::cast_precision_loss)] // Megabytes.
                    let share = 100.0 * mb as f64 / m.ram_mb as f64;
                    share
                } else {
                    0.0
                }
            );
        }
    }
}

/// A wait in milliseconds, or a dash when there were none.
fn wait(ms: u64, count: usize) -> String {
    if count == 0 {
        "-".to_owned()
    } else if ms < 1000 {
        format!("{ms} ms")
    } else {
        #[allow(clippy::cast_precision_loss)] // Milliseconds.
        let s = ms as f64 / 1000.0;
        format!("{s:.1} s")
    }
}

fn sessions<'a>(samples: &[&'a Sample]) -> Vec<Vec<&'a Sample>> {
    let mut sessions: Vec<Vec<&Sample>> = Vec::new();
    for &sample in samples {
        match sessions.iter_mut().find(|s| s[0].pid == sample.pid) {
            Some(session) => session.push(sample),
            None => sessions.push(vec![sample]),
        }
    }
    sessions
}

fn mac(samples: &[&Sample]) -> MacRow {
    let mut row = MacRow::default();
    let mut compressed = Vec::new();
    let mut under = Vec::new();
    for session in sessions(samples) {
        let mut last = None;
        for sample in session {
            let Some(system) = sample.system else {
                continue;
            };
            row.samples += 1;
            match system.pressure {
                Pressure::Normal => {}
                Pressure::Warn => row.warn += 1,
                Pressure::Critical => row.critical += 1,
            }
            if system.pressure != Pressure::Normal {
                under.push(sample.total_mb);
            }
            row.free_min = match (row.free_min, system.free_percent) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            row.swap_max_mb = row.swap_max_mb.max(system.swap_mb);
            row.ram_mb = row.ram_mb.max(system.ram_mb);
            compressed.push(system.compressed_mb);
            if let Some(last) = &last {
                row.swapped_out_mb += system.swapped_out_mb_since(last);
            }
            last = Some(system);
        }
    }
    let c = Waits::of(compressed);
    row.compressed_mb = (c.p50, c.max);
    row.tandem_under_pressure_mb = (!under.is_empty()).then(|| Waits::of(under).p50);
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Tabs;
    use crate::history::tests::report;
    use crate::report::Role;
    use crate::system::System;

    fn sample(pid: i32, at: u64, switches: u64, system: Option<System>) -> Sample {
        let mut s = Sample::new(
            &report(pid, &[(Role::Browser, 500)]),
            at,
            Some(Tabs {
                open: 10,
                views: 4,
                switches,
            }),
            &crate::history::Sites::new(),
        );
        s.system = system;
        s
    }

    #[test]
    fn waits_pick_percentiles() {
        let w = Waits::of((1..=10).rev().map(|n| n * 100).collect());
        assert_eq!((w.count, w.p50, w.p90, w.max), (10, 500, 900, 1000));
        assert_eq!(Waits::of(Vec::new()), Waits::default());
    }

    #[test]
    fn savings_sit_next_to_the_reloads_they_caused() {
        let notes = [
            Note::Unload {
                at: 0,
                pid: 1,
                reason: Reason::Idle,
                tabs: 4,
                freed_mb: 600,
            },
            Note::Unload {
                at: 0,
                pid: 1,
                reason: Reason::Pressure,
                tabs: 1,
                freed_mb: 250,
            },
            Note::Return {
                at: 0,
                pid: 1,
                reason: Reason::Idle,
                away_s: 1800,
                unloaded_s: 1200,
                commit_ms: Some(300),
                done_ms: 1500,
            },
            Note::Step {
                at: 0,
                pid: 1,
                cached: true,
                commit_ms: 5,
                done_ms: 5,
            },
            Note::Step {
                at: 0,
                pid: 1,
                cached: false,
                commit_ms: 200,
                done_ms: 800,
            },
        ];
        let calm = System {
            ram_mb: 16384,
            page_bytes: 16 << 10,
            compressed_mb: 1000,
            free_percent: Some(60),
            ..System::default()
        };
        let short = System {
            pressure: Pressure::Warn,
            swapouts: 6400,
            swap_mb: 512,
            compressed_mb: 3000,
            free_percent: Some(20),
            ..calm
        };
        let samples = [
            sample(1, 0, 0, Some(calm)),
            sample(1, 1800, 10, Some(short)),
            sample(1, 7200, 20, Some(calm)),
            // A second session counts its own switches.
            sample(2, 9000, 5, None),
        ];
        let samples: Vec<&Sample> = samples.iter().collect();
        let notes: Vec<&Note> = notes.iter().collect();
        let feel = Feel::of(&samples, &notes);

        let idle = feel.reasons[Reason::Idle.index()];
        assert_eq!((idle.unloads, idle.freed_mb, idle.returns), (4, 600, 1));
        assert_eq!(idle.never_back(), 3);
        assert_eq!(
            (idle.wait.p50, idle.commit.p50, idle.away_min),
            (1500, 300, 30)
        );
        assert_eq!(feel.reasons[Reason::Pressure.index()].never_back(), 1);
        assert_eq!(feel.switches, 25);
        assert!((feel.hours - 2.0).abs() < 1e-9);
        assert_eq!(feel.active_hours, 2);
        assert_eq!((feel.steps, feel.step_misses.count), (2, 1));
        assert_eq!(feel.mac.samples, 3);
        assert_eq!(feel.mac.warn, 1);
        assert_eq!(feel.mac.free_min, Some(20));
        assert_eq!(feel.mac.swapped_out_mb, 100);
        assert_eq!(feel.mac.tandem_under_pressure_mb, Some(500));

        let text = feel.text();
        assert!(text.contains("1 reload in 2.0 hours run"), "{text}");
        assert!(text.contains("4.0% of 25 tab switches"), "{text}");
        assert!(text.contains("2 steps, 1 loaded again (50%)"), "{text}");
        assert!(text.contains("warning 33.3% of minutes"), "{text}");
    }
}
