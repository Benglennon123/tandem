//! The three benchmarks from browserbench.org, and how to drive each from outside
//! the page: when it is ready, how to start it, when it is done and how to read its
//! score. Every browser runs the same scripts over DevTools.
//!
//! Each benchmark runs as the site ships it, with its own defaults. The quick form is
//! only for checking that the automation works, and its numbers are not valid.

use std::time::Duration;

use clap::ValueEnum;
use serde::Serialize;

/// One of the standard browser speed benchmarks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Bench {
    /// Speedometer 3.1: web app responsiveness, 10 iterations by default.
    Speedometer,
    /// JetStream 2.2: JavaScript and WebAssembly.
    Jetstream,
    /// MotionMark 1.3: graphics.
    Motionmark,
}

impl Bench {
    /// Every benchmark, in the order a run takes them.
    pub(crate) const ALL: [Bench; 3] = [Bench::Speedometer, Bench::Jetstream, Bench::Motionmark];

    /// Its name in the report.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Bench::Speedometer => "Speedometer 3.1",
            Bench::Jetstream => "JetStream 2.2",
            Bench::Motionmark => "MotionMark 1.3",
        }
    }

    /// The page to open. `quick` makes the run short: one Speedometer iteration and
    /// one JetStream test. MotionMark shortens to one test through [`Bench::start`].
    pub(crate) fn url(self, quick: bool) -> &'static str {
        match (self, quick) {
            (Bench::Speedometer, false) => "https://browserbench.org/Speedometer3.1/",
            (Bench::Speedometer, true) => {
                "https://browserbench.org/Speedometer3.1/?iterationCount=1"
            }
            (Bench::Jetstream, false) => "https://browserbench.org/JetStream2.2/",
            (Bench::Jetstream, true) => "https://browserbench.org/JetStream2.2/?test=richards",
            (Bench::Motionmark, _) => "https://browserbench.org/MotionMark1.3/",
        }
    }

    /// The longest a run may take, start to score, before it counts as failed. About
    /// three times what each takes on an M-series Mac. A quick run gets 3 minutes, so
    /// a stalled check fails fast.
    pub(crate) fn limit(self, quick: bool) -> Duration {
        if quick {
            return Duration::from_secs(3 * 60);
        }
        match self {
            Bench::Speedometer => Duration::from_secs(8 * 60),
            Bench::Jetstream => Duration::from_secs(15 * 60),
            Bench::Motionmark => Duration::from_secs(15 * 60),
        }
    }

    /// True once the page can start: loaded, and for JetStream with its files
    /// fetched, for MotionMark with the display's frame rate found.
    pub(crate) fn ready(self) -> &'static str {
        match self {
            Bench::Speedometer => {
                "document.readyState === 'complete' && typeof benchmarkClient === 'object' \
                 && !!document.querySelector('.start-tests-button')"
            }
            Bench::Jetstream => {
                "document.readyState === 'complete' && typeof JetStream === 'object' \
                 && (!!document.querySelector('#status a.button') || !allIsGood)"
            }
            Bench::Motionmark => {
                "document.readyState === 'complete' && typeof benchmarkController === 'object' \
                 && !!document.getElementById('start-button') \
                 && !document.getElementById('start-button').disabled"
            }
        }
    }

    /// Starts the benchmark, as its start button does, and returns at once.
    pub(crate) fn start(self, quick: bool) -> String {
        match self {
            Bench::Speedometer => "(benchmarkClient.start(), true)".to_owned(),
            // `start` is async and resolves when the run ends. Its outcome is kept
            // for `done`, since a failed test leaves the summary unfinished.
            Bench::Jetstream => "(globalThis.__webbench = {}, JetStream.start().then(\
                 () => { __webbench.done = true; }, \
                 (e) => { __webbench.error = String(e); }), true)"
                .to_owned(),
            Bench::Motionmark => {
                // Quick: only the first of its 8 tests, for 5 s instead of 30 s. Even
                // shortened, each test takes about a minute.
                let shorten = if quick {
                    "Suites[0].tests.splice(1), \
                     benchmarkController.benchmarkDefaultParameters['test-interval'] = 5, "
                } else {
                    ""
                };
                format!("({shorten}benchmarkController.startBenchmark(), true)")
            }
        }
    }

    /// True once the run has ended, with a score or an error.
    pub(crate) fn done(self) -> &'static str {
        match self {
            Bench::Speedometer => "benchmarkClient._hasResults && !benchmarkClient._isRunning",
            Bench::Jetstream => {
                "!allIsGood || !!(globalThis.__webbench \
                 && (__webbench.done || __webbench.error))"
            }
            Bench::Motionmark => "document.body.classList.contains('showing-results')",
        }
    }

    /// Reads the result as `{ score, shown, low, high, fps, error }`. `score` is the
    /// unrounded number the page computes. `shown` is the text the page displays,
    /// kept to check the two agree.
    pub(crate) fn read(self) -> &'static str {
        match self {
            Bench::Speedometer => {
                "(() => { const v = benchmarkClient._measuredValuesList.map((m) => m.score); \
                 const shown = document.getElementById('result-number').textContent.trim(); \
                 const mean = v.reduce((a, b) => a + b, 0) / v.length; \
                 return { score: v.length ? mean : null, shown, iterations: v.length, \
                 error: shown === 'Error' ? 'the page reported an error' : null }; })()"
            }
            Bench::Jetstream => {
                "(() => { const err = (globalThis.__webbench && __webbench.error) \
                 || (allIsGood ? null : 'the page reported an error'); \
                 const scores = JetStream.benchmarks.map((b) => b.score); \
                 const el = document.querySelector('#result-summary .score'); \
                 return { score: err ? null : geomean(scores), \
                 shown: el ? el.textContent.trim() : '', iterations: scores.length, \
                 error: err }; })()"
            }
            Bench::Motionmark => {
                "(() => { const r = benchmarkRunnerClient.results; \
                 const el = document.querySelector('#results .score'); \
                 return { score: r.score, low: r.scoreLowerBound, high: r.scoreUpperBound, \
                 fps: r._targetFrameRate, shown: el ? el.textContent.trim() : '', \
                 error: Number.isFinite(r.score) ? null : 'no score' }; })()"
            }
        }
    }
}

/// Where a page that never finished had got to: its address, the body's classes and
/// the iframe it was running, plus a count of animation frames over one second.
pub(crate) const STUCK: &str = "new Promise((done) => { let frames = 0; \
     const tick = () => { frames++; requestAnimationFrame(tick); }; \
     requestAnimationFrame(tick); setTimeout(() => done({ url: location.href, \
     body: document.body.className, \
     frame: (document.querySelector('iframe') || {}).src || null, \
     frames_per_second: frames }), 1000); })";

/// What the page's window was like, read at every poll in every browser. A hidden or
/// unfocused page is throttled, which makes the run invalid.
pub(crate) const WINDOW: &str = "({ visible: document.visibilityState === 'visible', \
     focused: document.hasFocus(), width: innerWidth, height: innerHeight, \
     dpr: devicePixelRatio })";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bench_is_on_browserbench_with_its_version() {
        for bench in Bench::ALL {
            for quick in [false, true] {
                let url = bench.url(quick);
                assert!(url.starts_with("https://browserbench.org/"), "{url}");
                let version = bench.title().rsplit(' ').next().unwrap_or_default();
                assert!(url.contains(version), "{url} is not {}", bench.title());
            }
        }
    }

    #[test]
    fn a_full_run_uses_each_benchmarks_defaults() {
        for bench in Bench::ALL {
            assert!(!bench.url(false).contains('?'), "{}", bench.url(false));
            assert!(!bench.start(false).contains("test-interval"));
            assert!(!bench.start(false).contains("splice"));
        }
        assert!(
            Bench::Motionmark
                .start(true)
                .contains("'test-interval'] = 5")
        );
    }

    #[test]
    fn a_quick_run_fails_fast() {
        for bench in Bench::ALL {
            assert!(bench.limit(true) < bench.limit(false), "{bench:?}");
        }
    }

    #[test]
    fn start_returns_at_once() {
        // `awaitPromise` would wait for a whole JetStream run if start returned its
        // promise, so every start ends in a plain value.
        for bench in Bench::ALL {
            assert!(bench.start(false).ends_with(", true)"), "{bench:?}");
        }
    }

    #[test]
    fn scripts_balance_their_brackets() {
        for bench in Bench::ALL {
            for script in [
                bench.ready(),
                bench.done(),
                bench.read(),
                STUCK,
                &bench.start(true),
            ] {
                for (open, close) in [('(', ')'), ('{', '}'), ('[', ']')] {
                    let opened = script.matches(open).count();
                    assert_eq!(opened, script.matches(close).count(), "{script}");
                }
            }
        }
    }
}
