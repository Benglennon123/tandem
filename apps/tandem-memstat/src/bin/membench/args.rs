//! The command line, and the plan it makes: which browsers and variants to run,
//! on which pages, on what schedule.
//!
//! Two modes share one benchmark. The session compares browsers as a person uses
//! them: tabs opened one by one to 10, 30 and 60, then 15 and 45 minutes away. The
//! human runs it. `--quick` compares tandem with variants of itself on six
//! fixture pages, in the background, in a few minutes.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context as _, bail};
use clap::Parser;

use tandem_memstat::pages::read_pages;

use crate::browser::{Browser, Kind};
use crate::schedule::Schedule;

/// The quick dwell off screen. With the display asleep, Chrome hides the tab it
/// leaves only about 1 s later, as no frame of the new tab ever reaches the
/// screen. A tab that opens before then leaves the last one visible for good:
/// at 1000 ms every tab stayed visible, at 1100 ms and more only the front one.
/// See docs/research/instant-everything/chrome-mem-tabs.md.
const OFF_SCREEN_DWELL_MS: u64 = 1500;

/// Compare the memory tandem and other browsers use under the same load.
#[derive(Debug, Parser)]
#[command(version, about, args_override_self = true)]
pub(crate) struct Args {
    /// A browser to run: tandem, chrome, brave, edge, vivaldi, chromium, helium,
    /// ardia, firefox, zen, or a path to an .app, such as another tandem build.
    /// Repeat for each. The first is the baseline. Defaults to tandem and chrome, or tandem alone with --quick
    /// or --variant.
    #[arg(long = "browser", value_name = "NAME")]
    browsers: Vec<String>,
    /// A tandem variant: a name and the Chromium switches it adds, such as
    /// `lean=--disable-features=SpareRendererForSitePerProcess`. Repeat for each.
    /// Variants run after the browsers.
    #[arg(long = "variant", value_name = "NAME=SWITCHES")]
    variants: Vec<String>,
    /// An environment variable for a variant, such as
    /// `squeeze=TANDEM_MEMORY_PRESSURE=warn`. Only `TANDEM_` variables. Repeat for each.
    #[arg(long = "variant-env", value_name = "NAME=VAR=VALUE")]
    variant_env: Vec<String>,
    /// The quick loop: six fixture pages, tandem alone unless told otherwise,
    /// short timings, no idle and no prompt. Results go to target/membench/quick/.
    #[arg(long)]
    quick: bool,
    /// The tandem bundle to run. Build it with `just bundle-shell --release`.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    tandem_app: PathBuf,
    /// The pages to open, one URL per line, in order. `{port}` stands for the
    /// fixture server's port, which starts when a page uses it. Defaults to the
    /// session fixtures, or the quick ones with --quick.
    #[arg(long)]
    pages: Option<PathBuf>,
    /// The tab counts to measure at, such as 10,30,60. Defaults to 10,30,60, or
    /// every page with --quick.
    #[arg(long, value_delimiter = ',')]
    steps: Vec<usize>,
    /// Seconds to wait at each step before measuring, so pages settle. 60, or 30
    /// with --quick.
    #[arg(long)]
    hold: Option<u64>,
    /// Minutes after the last step to measure again while the browser is left
    /// alone, such as 15,45. 15,45, or none with --quick. 0 for none.
    #[arg(long, value_delimiter = ',')]
    idle: Vec<u64>,
    /// Milliseconds each new tab is on screen before the next opens, in every
    /// browser. 5000, or 1000 with --quick, or 1500 with --quick --off-screen.
    #[arg(long)]
    dwell: Option<u64>,
    /// Runs per browser. 3, or 2 with --quick.
    #[arg(long)]
    runs: Option<usize>,
    /// Seconds between samples. 5, or 3 with --quick.
    #[arg(long)]
    interval: Option<u64>,
    /// Seconds to rest between runs, so the Mac calms down. 10, or 3 with --quick.
    #[arg(long)]
    rest: Option<u64>,
    /// Where to write the JSON results. Defaults to target/membench/<time>.json.
    #[arg(long)]
    pub(crate) out: Option<PathBuf>,
    /// Keep every window off screen and never activate a browser, as the energy
    /// benchmark does, so a run with Chrome can go on beside the human's work.
    /// tandem gets `TANDEM_BENCH_OFF_SCREEN=1`. A Chromium browser opens its
    /// window off screen over DevTools. Tabs open with
    /// `PUT /json/new` alone. Each run prints how many pages said they were visible.
    #[arg(long)]
    off_screen: bool,
    /// Serve fixture pages with `Cache-Control: no-cache`, not `no-store`, for
    /// every browser. tandem keeps no picture of a `no-store` page, so a run that
    /// measures pictures or unloading behind them needs this.
    #[arg(long)]
    pub(crate) fixtures_cacheable: bool,
    /// Start without asking first. On with --quick when only tandem runs.
    #[arg(long, short)]
    yes: bool,
    /// The day benchmark: tandem and its variants replay the same day of
    /// browsing, sped up, in the background. Reports memory next to reloads and
    /// waits. Results go to target/membench/day/.
    #[arg(long)]
    pub(crate) day: bool,
    /// The everyday benchmark: tandem and its variants walk through fixture sites,
    /// then sit in the background with one page in front, past two cache reliefs.
    /// Reports memory by role next to one person's history. Takes --idle for the
    /// minutes away. Results go to target/membench/everyday/.
    #[arg(long, conflicts_with = "day")]
    pub(crate) everyday: bool,
    /// With --day, hours of the day to replay.
    #[arg(long, default_value_t = 6.0, requires = "day")]
    pub(crate) day_hours: f64,
    /// With --day, how many times faster than real time the day runs.
    #[arg(long, default_value_t = 30.0, requires = "day")]
    pub(crate) day_scale: f64,
    /// With --day, the seed the day's choices come from.
    #[arg(long, default_value_t = 1, requires = "day")]
    pub(crate) day_seed: u64,
    /// With --day, minutes of pretend warning memory pressure from the middle of
    /// the day. 0 for none.
    #[arg(long, default_value_t = 0, requires = "day")]
    pub(crate) day_squeeze: u64,
}

/// What the benchmark will do.
#[derive(Debug)]
pub(crate) struct Plan {
    /// Browsers and variants, the baseline first.
    pub(crate) subjects: Vec<Browser>,
    /// The pages file, with `{port}` still in it.
    pub(crate) pages: PathBuf,
    /// Whether this is the quick loop.
    pub(crate) quick: bool,
    /// Runs per subject.
    pub(crate) runs: usize,
    /// The schedule every run follows.
    pub(crate) schedule: Schedule,
    /// Rest between runs.
    pub(crate) rest: Duration,
    /// Whether to ask before starting.
    pub(crate) ask: bool,
    /// Whether windows stay off screen and no browser is activated.
    pub(crate) off_screen: bool,
}

impl Args {
    /// Resolves browsers and variants and fills in the mode's defaults.
    pub(crate) fn plan(&self) -> anyhow::Result<Plan> {
        let quick = self.in_background();
        let pick = |given: Option<u64>, full: u64, fast: u64| {
            given.unwrap_or(if quick { fast } else { full })
        };
        let mut subjects = self
            .default_browsers()
            .iter()
            .map(|b| Browser::resolve(b, &self.tandem_app))
            .collect::<anyhow::Result<Vec<_>>>()?;
        for spec in &self.variants {
            let (name, switches) = parse_variant(spec)?;
            let mut variant = Browser::resolve("tandem", &self.tandem_app)?;
            variant.name = name.to_owned();
            variant.switches = Some(switches.to_owned());
            subjects.push(variant);
        }
        for spec in &self.variant_env {
            let (name, var) = parse_variant(spec)?;
            if !var.starts_with("TANDEM_") || !var.contains('=') {
                bail!("variant env {spec}: write it as NAME=TANDEM_VAR=VALUE");
            }
            let Some(variant) = subjects
                .iter_mut()
                .find(|s| s.name == name && s.switches.is_some())
            else {
                bail!("variant env {spec}: no --variant named {name}");
            };
            variant.env.push(var.to_owned());
        }
        if let Some(dup) = duplicate(&subjects) {
            bail!("two runs are named {dup}. Give each variant its own name");
        }
        let pages = self.pages.clone().unwrap_or_else(|| {
            if self.everyday {
                tandem_memstat::fixtures::dir().join("everyday.txt")
            } else {
                default_pages(quick)
            }
        });
        let count = read_pages(&pages)?.len();
        let schedule = self.schedule(count);
        schedule
            .check(count)
            .with_context(|| format!("{}", pages.display()))?;
        Ok(Plan {
            pages,
            quick,
            runs: self.runs.unwrap_or(if quick { 2 } else { 3 }),
            schedule,
            rest: Duration::from_secs(pick(self.rest, 10, 3)),
            // The quick loop runs in the background, so it asks only when another
            // browser, which takes focus, is in it.
            ask: !self.yes
                && !(quick && (self.off_screen || subjects.iter().all(|s| s.kind == Kind::Tandem))),
            off_screen: self.off_screen,
            subjects,
        })
    }

    /// Whether the mode runs in the background, with the quick loop's timings.
    fn in_background(&self) -> bool {
        self.quick || self.day || self.everyday
    }

    /// The schedule for `count` pages, with the mode's defaults.
    fn schedule(&self, count: usize) -> Schedule {
        let quick = self.in_background();
        let pick = |given: Option<u64>, full: u64, fast: u64| {
            given.unwrap_or(if quick { fast } else { full })
        };
        let steps = match (&self.steps[..], quick) {
            ([], true) => vec![count],
            ([], false) => vec![10, 30, 60],
            (steps, _) => steps.to_vec(),
        };
        Schedule {
            // Every browser gets the same dwell.
            dwell: Duration::from_millis(pick(
                self.dwell,
                5000,
                if self.off_screen {
                    OFF_SCREEN_DWELL_MS
                } else {
                    1000
                },
            )),
            steps,
            hold: Duration::from_secs(pick(self.hold, 60, 30)),
            idle: match (&self.idle[..], quick) {
                ([], true) | ([0], _) => Vec::new(),
                ([], false) => vec![Duration::from_secs(15 * 60), Duration::from_secs(45 * 60)],
                (minutes, _) => minutes
                    .iter()
                    .map(|m| Duration::from_secs(m * 60))
                    .collect(),
            },
            interval: Duration::from_secs(pick(self.interval, 5, 3).max(1)),
        }
    }

    fn default_browsers(&self) -> Vec<String> {
        if !self.browsers.is_empty() {
            self.browsers.clone()
        } else if self.in_background() || !self.variants.is_empty() {
            vec!["tandem".into()]
        } else {
            vec!["tandem".into(), "chrome".into()]
        }
    }
}

/// Splits `lean=--a --b` into its name and switches.
fn parse_variant(spec: &str) -> anyhow::Result<(&str, &str)> {
    let (name, switches) = spec
        .split_once('=')
        .with_context(|| format!("variant {spec}: write it as NAME=SWITCHES"))?;
    let name = name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("variant {spec}: a name is letters, digits, - and _");
    }
    Ok((name, switches.trim()))
}

fn duplicate(subjects: &[Browser]) -> Option<&str> {
    subjects.iter().enumerate().find_map(|(i, s)| {
        subjects[..i]
            .iter()
            .any(|t| t.name == s.name)
            .then_some(s.name.as_str())
    })
}

fn default_pages(quick: bool) -> PathBuf {
    tandem_memstat::fixtures::dir().join(if quick { "pages.txt" } else { "session.txt" })
}

/// The live sites, for checking a session result against the real web.
#[cfg(test)]
fn live_pages() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/pages.txt")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{uses_fixtures, with_port};

    #[test]
    fn fixture_pages_get_the_port() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("p.txt");
        std::fs::write(&file, "http://a.localhost:{port}/a.html\n")?;
        let pages = read_pages(&file)?;
        assert!(uses_fixtures(&pages));
        assert_eq!(with_port(&pages, 80), ["http://a.localhost:80/a.html"]);
        assert!(!uses_fixtures(&read_pages(&live_pages())?));
        std::fs::write(&file, "not a url\n")?;
        assert!(read_pages(&file).is_err());
        Ok(())
    }

    #[test]
    fn the_session_measures_three_steps_then_away_at_15_and_45_minutes() {
        let session = Args::parse_from(["membench"]).schedule(60);
        assert_eq!(session.steps, [10, 30, 60]);
        assert_eq!(
            session.idle,
            [Duration::from_secs(900), Duration::from_secs(2700)]
        );
        assert_eq!(session.dwell, Duration::from_secs(5));
        let quick = Args::parse_from(["membench", "--quick"]).schedule(6);
        assert_eq!((quick.steps, quick.idle), (vec![6], Vec::new()));
        let live = Args::parse_from(["membench", "--steps", "10", "--idle", "0"]).schedule(10);
        assert_eq!((live.steps, live.idle), (vec![10], Vec::new()));
        assert_eq!(quick.dwell, Duration::from_secs(1));
        let off = Args::parse_from(["membench", "--quick", "--off-screen"]).schedule(20);
        assert_eq!(off.dwell, Duration::from_millis(1500));
        let given = Args::parse_from(["membench", "--quick", "--off-screen", "--dwell", "900"]);
        assert_eq!(given.schedule(20).dwell, Duration::from_millis(900));
    }

    #[test]
    fn the_fixture_lists_fit_their_steps() -> anyhow::Result<()> {
        assert!(read_pages(&default_pages(false))?.len() >= 60);
        assert_eq!(read_pages(&default_pages(true))?.len(), 6);
        Ok(())
    }

    #[test]
    fn variants_split_on_the_first_equals() -> anyhow::Result<()> {
        assert_eq!(
            parse_variant("lean=--disable-features=A,B --x")?,
            ("lean", "--disable-features=A,B --x")
        );
        assert_eq!(parse_variant("base=")?, ("base", ""));
        assert!(parse_variant("no switches").is_err());
        assert!(parse_variant("bad name=--x").is_err());
        Ok(())
    }

    #[test]
    fn quick_defaults_to_tandem_and_short_timings() {
        let args = Args::parse_from(["membench", "--quick"]);
        assert_eq!(args.default_browsers(), ["tandem"]);
        let args = Args::parse_from(["membench", "--variant", "a=--x"]);
        assert_eq!(args.default_browsers(), ["tandem"]);
        let args = Args::parse_from(["membench"]);
        assert_eq!(args.default_browsers(), ["tandem", "chrome"]);
    }

    #[test]
    fn two_runs_with_one_name_are_refused() {
        let b = |name: &str| Browser {
            name: name.into(),
            kind: Kind::Tandem,
            app: "/t.app".into(),
            version: "1".into(),
            switches: None,
            env: Vec::new(),
        };
        assert_eq!(duplicate(&[b("tandem"), b("lean")]), None);
        assert_eq!(
            duplicate(&[b("tandem"), b("lean"), b("tandem")]),
            Some("tandem")
        );
    }
}
