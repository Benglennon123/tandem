//! The day benchmark: a day of browsing replayed in a background run, so memory
//! and the reloads it costs can be measured together.
//!
//! `just mem-day` writes a script and launches tandem in the background with
//! `TANDEM_BENCH_DAY` naming it. Each line is one step:
//!
//! - `wait SECS`: day time passes.
//! - `open URL`: opens a tab in front. Tabs are numbered from 1, the launch tab
//!   first.
//! - `show N`: brings tab N to the front, as clicking its row does.
//! - `go URL`: loads URL in the front tab, as following a link does.
//! - `back`: goes back one page in the front tab.
//! - `close N`: closes tab N.
//! - `return`: every window comes back in sight, as when the human returns. Tabs
//!   that unloaded while the human was away load again. The script's human is at
//!   the browser, so only `TANDEM_BENCH_AWAY_AFTER_SECS` turns that rule on.
//! - `pressure LEVEL`: pretends macOS reports `normal`, `warn` or `critical`.
//!
//! `TANDEM_BENCH_TIME_SCALE` speeds the day up: waits, the unload time, the wait
//! under pressure and the unload check all divide by it. Chromium's own timers,
//! such as the back/forward cache's ten minutes, do not. The variables below tune
//! unloading for one run, so the benchmark can try settings side by side.
//! Nothing here runs without `TANDEM_BENCH_DAY`, except the unload overrides.
//! It never takes focus or shows the window. See docs/performance.md.

use std::cell::RefCell;
use std::time::Duration;

use tandem_core::TabId;
use tandem_engine_cef::embed::post_to_ui;
use tandem_memory::Pressure;
use tandem_ui_mac::model::{Command, UnloadPolicy};

/// The script to run.
const DAY_ENV: &str = "TANDEM_BENCH_DAY";
/// How many times faster than real time the day runs.
const SCALE_ENV: &str = "TANDEM_BENCH_TIME_SCALE";
/// Day-time seconds off screen before a tab unloads, over the setting.
const AFTER_ENV: &str = "TANDEM_BENCH_UNLOAD_AFTER_SECS";
/// Day-time seconds off screen before a tab can unload under pressure.
const PRESSURE_AFTER_ENV: &str = "TANDEM_BENCH_PRESSURE_AFTER_SECS";
/// Day-time seconds off screen before a quiet tab unloads with
/// `TANDEM_ONE_LIVE_PAGE`, over its 120.
const SOON_AFTER_ENV: &str = "TANDEM_BENCH_SOON_AFTER_SECS";
/// Day-time seconds away before the front page unloads, over its 30 minutes.
const AWAY_AFTER_ENV: &str = "TANDEM_BENCH_AWAY_AFTER_SECS";
/// The least a tab must hold to unload under pressure, in megabytes.
const PRESSURE_MIN_ENV: &str = "TANDEM_BENCH_PRESSURE_MIN_MB";

/// One step of the script.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Wait(Duration),
    Open(String),
    Show(usize),
    Go(String),
    Back,
    Close(usize),
    Return,
    Pressure(Pressure),
}

/// The script's steps. Blank lines and lines starting with `#` are skipped.
fn parse(text: &str) -> Result<Vec<Step>, String> {
    text.lines()
        .map(str::trim)
        .enumerate()
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(i, line)| step(line).ok_or_else(|| format!("line {}: {line}", i + 1)))
        .collect()
}

fn step(line: &str) -> Option<Step> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let number = || rest.parse::<usize>().ok().filter(|&n| n > 0);
    Some(match word {
        "wait" => Step::Wait(Duration::from_secs_f64(
            rest.parse::<f64>()
                .ok()
                .filter(|s| s.is_finite() && *s >= 0.0)?,
        )),
        "open" if !rest.is_empty() => Step::Open(rest.to_owned()),
        "go" if !rest.is_empty() => Step::Go(rest.to_owned()),
        "show" => Step::Show(number()?),
        "close" => Step::Close(number()?),
        "back" if rest.is_empty() => Step::Back,
        "return" if rest.is_empty() => Step::Return,
        "pressure" => Step::Pressure(tandem_memory::Pressure::from_name(rest)?),
        _ => return None,
    })
}

/// How many times faster than real time the day runs. 1 without the variable.
fn scale() -> f64 {
    std::env::var(SCALE_ENV)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

fn env_secs(name: &str) -> Option<Duration> {
    let secs = std::env::var(name).ok()?.parse::<u64>().ok()?;
    Some(Duration::from_secs(secs))
}

/// `policy` with the benchmark's overrides, sped up by the time scale.
pub(crate) fn policy(policy: UnloadPolicy) -> UnloadPolicy {
    let scale = scale();
    let after = match env_secs(AFTER_ENV) {
        Some(after) if after.is_zero() => None,
        Some(after) => Some(after),
        None => policy.after,
    };
    let away = match env_secs(AWAY_AFTER_ENV) {
        Some(away) => Some(away).filter(|a| !a.is_zero()),
        None => policy.away.filter(|_| std::env::var_os(DAY_ENV).is_none()),
    };
    let min_mb = std::env::var(PRESSURE_MIN_ENV)
        .ok()
        .and_then(|mb| mb.parse::<u64>().ok());
    UnloadPolicy {
        after: after.map(|a| a.div_f64(scale)),
        pressure_after: env_secs(PRESSURE_AFTER_ENV)
            .unwrap_or(policy.pressure_after)
            .div_f64(scale),
        pressure_min_bytes: min_mb.map_or(policy.pressure_min_bytes, |mb| mb << 20),
        soon: policy
            .soon
            .map(|s| env_secs(SOON_AFTER_ENV).unwrap_or(s).div_f64(scale)),
        away: away.map(|a| a.div_f64(scale)),
    }
}

/// How often the unload check runs: `every`, sped up by the time scale.
pub(crate) fn check_every(every: Duration) -> Duration {
    every.div_f64(scale()).max(Duration::from_secs(1))
}

thread_local! {
    /// The script's tabs, by number less one. Main thread only.
    static TABS: RefCell<Vec<Option<TabId>>> = const { RefCell::new(Vec::new()) };
}

/// Starts the script named by `TANDEM_BENCH_DAY`, if there is one. Call once the
/// first window is up.
pub(crate) fn start() {
    let Some(path) = std::env::var_os(DAY_ENV) else {
        return;
    };
    let steps = match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|text| parse(&text))
    {
        Ok(steps) => steps,
        Err(error) => {
            tracing::error!(%error, "the day script will not run");
            return;
        }
    };
    let scale = scale();
    tracing::info!(steps = steps.len(), scale, "day script starts");
    let spawned = std::thread::Builder::new()
        .name("tandem-bench-day".to_owned())
        .spawn(move || {
            if !post_to_ui(note_launch_tab) {
                return;
            }
            for step in steps {
                if let Step::Wait(wait) = step {
                    std::thread::sleep(wait.div_f64(scale));
                    continue;
                }
                if !post_to_ui(move || run(step)) {
                    return;
                }
            }
            let _ = post_to_ui(|| tracing::info!("day script done"));
        });
    if let Err(error) = spawned {
        tracing::error!(%error, "the day script will not run");
    }
}

/// The launch window's front tab is tab 1.
fn note_launch_tab() {
    let first = super::windows()
        .and_then(|w| w.most_recent_normal())
        .and_then(|chrome| chrome.browser())
        .and_then(|b| b.active_tab().map(|t| t.id));
    TABS.with(|t| t.borrow_mut().push(first));
}

fn tab(n: usize) -> Option<TabId> {
    TABS.with(|t| t.borrow().get(n - 1).copied().flatten())
}

/// The tab in front of the most recent window.
fn front() -> Option<TabId> {
    super::windows()?
        .most_recent_normal()?
        .browser()?
        .active_tab()
        .map(|t| t.id)
}

fn run(step: Step) {
    let Some(windows) = super::windows() else {
        return;
    };
    match step {
        Step::Wait(_) => {}
        Step::Open(url) => {
            let opened = windows.most_recent_normal().and_then(|c| c.open_tab(&url));
            TABS.with(|t| t.borrow_mut().push(opened));
        }
        Step::Show(n) => {
            if let Some(tab) = tab(n) {
                windows.with_tab(tab, |chrome| chrome.select_tab(tab));
            }
        }
        Step::Go(url) => {
            if let Some(tab) = front() {
                super::load_in_tab(tab, url);
            }
        }
        Step::Back => {
            if let Some(tab) = front() {
                windows.with_tab(tab, |chrome| chrome.perform(Command::Back));
            }
        }
        Step::Close(n) => {
            if let Some(tab) = tab(n) {
                windows.with_tab(tab, |chrome| {
                    if chrome.select_tab(tab) {
                        chrome.perform(Command::CloseTab);
                    }
                });
                TABS.with(|t| {
                    if let Some(slot) = t.borrow_mut().get_mut(n - 1) {
                        *slot = None;
                    }
                });
            }
        }
        Step::Return => windows.each(|chrome| {
            tracing::info!("day script comes back");
            chrome.back_in_sight();
        }),
        Step::Pressure(level) => {
            tracing::info!(?level, "day script pretends memory pressure");
            tandem_memory::pretend(Some(level));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_parse_line_by_line() {
        let text = "# a day\nopen http://a.localhost/\n\nwait 90\nshow 2\ngo http://b.localhost/x\nback\nclose 3\nreturn\npressure warn\nwait 0.5\n";
        assert_eq!(
            parse(text),
            Ok(vec![
                Step::Open("http://a.localhost/".into()),
                Step::Wait(Duration::from_secs(90)),
                Step::Show(2),
                Step::Go("http://b.localhost/x".into()),
                Step::Back,
                Step::Close(3),
                Step::Return,
                Step::Pressure(Pressure::Warn),
                Step::Wait(Duration::from_millis(500)),
            ])
        );
    }

    #[test]
    fn bad_lines_name_themselves() {
        assert_eq!(parse("wait\nshow 0"), Err("line 1: wait".into()));
        assert_eq!(parse("show 0"), Err("line 1: show 0".into()));
        assert_eq!(parse("open"), Err("line 1: open".into()));
        assert_eq!(parse("fly 3"), Err("line 1: fly 3".into()));
        assert_eq!(parse("wait -2"), Err("line 1: wait -2".into()));
    }
}
