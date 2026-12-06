//! Replays a history file through the load-ahead predictors and prints hit rate,
//! wasted loads and memory for each. Counts and rates only, never a URL.
//!
//! `just predict-replay <path/to/history.sqlite> [--from 0.5] [--to 1] [--all]`.
//! The file is opened read-only.

// A counting allocator measures the model's heap. It is the only unsafe here.
#![allow(unsafe_code)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime};

use anyhow::Context as _;
use tandem_ui_mac::model::predict::sim::{Moment, Report, replay_counting};
use tandem_ui_mac::model::predict::{
    Blend, Budget, CommandBar, Learned, PAGE_BYTES, Predictor, Share,
};

/// Counts live heap bytes, so the model's memory is measured, not guessed.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards to the system allocator unchanged and only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's contract, passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// Pages at once and the least confidence loaded, for each replay.
const BUDGETS: [(usize, f32); 9] = [
    (1, 0.05),
    (1, 0.1),
    (1, 0.15),
    (1, 0.2),
    (1, 0.3),
    (1, 0.5),
    (1, 0.7),
    (2, 0.1),
    (2, 0.2),
];

fn main() -> anyhow::Result<()> {
    let path: PathBuf = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .context("usage: predict_replay <history.sqlite>")?;
    let visits = tandem_history::sequence::human_visits(&path).context("reading history")?;
    let refs: Vec<(&str, SystemTime)> = visits.iter().map(|v| (v.url.as_str(), v.at)).collect();
    let mut out = std::io::stdout().lock();
    // The model the app keeps, built as the app builds it, and its heap.
    let before = LIVE.load(Ordering::Relaxed);
    let start = Instant::now();
    let learned = Learned::from_visits(refs.iter().copied());
    let built = start.elapsed();
    let heap = LIVE.load(Ordering::Relaxed).saturating_sub(before);
    writeln!(
        out,
        "model: {} pages, {:.2} MB of heap, built in {} ms",
        learned.pages().len(),
        heap as f64 / (1024.0 * 1024.0),
        built.as_millis()
    )?;
    drop(learned);
    writeln!(
        out,
        "{} human visits. cover: hits per visit to a page seen before. prec: hits per load.",
        refs.len()
    )?;
    writeln!(
        out,
        "{:<34} {:<9} {:>5} {:>5} {:>7} {:>7} {:>5} {:>6} {:>6} {:>7} {:>7} {:>6}",
        "predictor",
        "moment",
        "pages",
        "conf",
        "cover",
        "prec",
        "hits",
        "loads",
        "waste",
        "MB/nav",
        "hit/GB",
        "ms"
    )?;
    let mut predictors: Vec<(String, Box<dyn Predictor>)> =
        vec![("command bar (0054)".into(), Box::new(CommandBar))];
    for novelty in [3.0, 10.0, 20.0, 40.0] {
        predictors.push((
            format!("share new={novelty}"),
            Box::new(Share {
                novelty,
                ..Share::default()
            }),
        ));
        for (next_weight, day_weight) in
            [(0.0, 0.0), (0.5, 0.0), (0.8, 0.0), (0.5, 0.5), (0.5, 1.0)]
        {
            predictors.push((
                format!("blend new={novelty} next={next_weight} day={day_weight}"),
                Box::new(Blend {
                    novelty,
                    next_weight,
                    day_weight,
                    ..Blend::default()
                }),
            ));
        }
    }
    let moments = [
        ("typed 2", Moment::Typed { chars: 2 }),
        ("typed 3", Moment::Typed { chars: 3 }),
        ("typed 4", Moment::Typed { chars: 4 }),
        ("idle", Moment::Idle),
    ];
    let args: Vec<String> = std::env::args().collect();
    let all = args.iter().any(|a| a == "--all");
    // --from 0.5 --to 0.75 counts only that part of the visits, by position: tune
    // on one part, then check the settings on a later part they never saw. The
    // predictors learn from every visit before either way.
    let fraction = |flag: &str, default: f64| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(default)
            .clamp(0.0, 1.0)
    };
    let at = |f: f64| (f * refs.len() as f64).round() as usize;
    let counted = at(fraction("--from", 0.0))..at(fraction("--to", 1.0));
    writeln!(out, "counting visits {} to {}", counted.start, counted.end)?;
    for (mname, moment) in moments {
        let mut rows = Vec::new();
        for (pname, predictor) in &predictors {
            let baseline = pname.starts_with("command");
            for (pages, conf) in BUDGETS {
                if baseline && (pages, conf) != (1, 0.5) {
                    continue;
                }
                let budget = Budget {
                    pages,
                    bytes: PAGE_BYTES * pages as u64,
                    min_confidence: conf,
                };
                let start = Instant::now();
                let r =
                    replay_counting(&refs, counted.clone(), predictor.as_ref(), moment, &budget);
                anyhow::ensure!(r.over_budget == 0, "{pname} went over its budget");
                rows.push((pname.as_str(), budget, r, start.elapsed().as_millis()));
            }
        }
        // Without --all, the baseline and the rows no other row beats on both
        // coverage and memory: the choices worth making.
        let front = |r: &Report| {
            !rows.iter().any(|(_, _, o, _)| {
                o.hits >= r.hits && o.bytes <= r.bytes && (o.hits > r.hits || o.bytes < r.bytes)
            })
        };
        let mut shown: Vec<_> = rows
            .iter()
            .filter(|(n, _, r, _)| all || n.starts_with("command") || r.hits > 0 && front(r))
            .collect();
        shown.sort_by(|a, b| a.2.hits.cmp(&b.2.hits).then(a.2.bytes.cmp(&b.2.bytes)));
        // Settings a moment ignores give the same replay. Show the first.
        shown.dedup_by(|a, b| a.2 == b.2);
        for (name, budget, r, ms) in shown {
            row(&mut out, name, mname, budget, r, *ms)?;
        }
        // The pick: the most hits per gigabyte among rows that hit at least as
        // often as the baseline, so a predictor cannot win by loading nothing.
        let floor = rows
            .iter()
            .find(|(n, ..)| n.starts_with("command"))
            .map_or(0, |(_, _, r, _)| r.hits.max(1));
        let pick = rows
            .iter()
            .filter(|(n, _, r, _)| !n.starts_with("command") && r.hits >= floor)
            .max_by(|a, b| a.2.hits_per_gb().total_cmp(&b.2.hits_per_gb()));
        if let Some((name, budget, r, ms)) = pick {
            write!(out, "pick, at least {floor} hits: ")?;
            row(&mut out, name, mname, budget, r, *ms)?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn row(
    out: &mut impl Write,
    predictor: &str,
    moment: &str,
    budget: &Budget,
    r: &Report,
    ms: u128,
) -> anyhow::Result<()> {
    writeln!(
        out,
        "{:<34} {:<9} {:>5} {:>5.2} {:>6.1}% {:>6.1}% {:>5} {:>6} {:>6} {:>7.1} {:>7.1} {:>6}",
        predictor,
        moment,
        budget.pages,
        budget.min_confidence,
        r.coverage() * 100.0,
        r.precision() * 100.0,
        r.hits,
        r.loads,
        r.wasted(),
        r.mb_per_navigation(),
        r.hits_per_gb(),
        ms
    )?;
    Ok(())
}
