//! The command line, and the plan it makes: which browsers and variants to run,
//! on which pages, for how long.
//!
//! Two modes share one benchmark. The full one compares browsers on live sites,
//! and the human runs it. `--quick` compares tandem with variants of itself on
//! local fixture pages, in the background, in a few minutes.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, bail};
use clap::Parser;

use crate::browser::{Browser, Kind};
use crate::run::Timing;

/// Compare the memory tandem and other browsers use for the same pages.
#[derive(Debug, Parser)]
#[command(version, about)]
pub(crate) struct Args {
    /// A browser to run: tandem, chrome, brave, edge, vivaldi, chromium, firefox, zen,
    /// or a path to an .app, such as another tandem build. Repeat for each. The first
    /// is the baseline. Defaults to tandem and chrome, or tandem alone with --quick
    /// or --variant.
    #[arg(long = "browser", value_name = "NAME")]
    browsers: Vec<String>,
    /// A tandem variant: a name and the Chromium switches it adds, such as
    /// `lean=--disable-features=SpareRendererForSitePerProcess`. Repeat for each.
    /// Variants run after the browsers.
    #[arg(long = "variant", value_name = "NAME=SWITCHES")]
    variants: Vec<String>,
    /// The quick loop: fixture pages, tandem alone unless told otherwise, shorter
    /// timings and no prompt. Results go to target/membench/quick/.
    #[arg(long)]
    quick: bool,
    /// Load the local fixture pages instead of live sites. On with --quick.
    #[arg(long)]
    fixtures: bool,
    /// The tandem bundle to run. Build it with `just bundle-shell --release`.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bundle/tandem-shell.app"))]
    tandem_app: PathBuf,
    /// The pages to open, one URL per line. `{port}` stands for the fixture
    /// server's port.
    #[arg(long)]
    pages: Option<PathBuf>,
    /// Runs per browser. 3, or 2 with --quick.
    #[arg(long)]
    runs: Option<usize>,
    /// Seconds the pages get to load and settle before the last sample. 90, or 30
    /// with --quick.
    #[arg(long)]
    settle: Option<u64>,
    /// Seconds between samples. 5, or 3 with --quick.
    #[arg(long)]
    interval: Option<u64>,
    /// Milliseconds each tab is on screen before the next, in every browser. 2000,
    /// or 1000 with --quick.
    #[arg(long)]
    dwell: Option<u64>,
    /// Seconds to rest between runs, so the Mac calms down. 10, or 3 with --quick.
    #[arg(long)]
    rest: Option<u64>,
    /// Where to write the JSON results. Defaults to target/membench/<time>.json.
    #[arg(long)]
    pub(crate) out: Option<PathBuf>,
    /// Start without asking first. On with --quick when only tandem runs.
    #[arg(long, short)]
    yes: bool,
}

/// What the benchmark will do.
#[derive(Debug)]
pub(crate) struct Plan {
    /// Browsers and variants, the baseline first.
    pub(crate) subjects: Vec<Browser>,
    /// The pages file, with `{port}` still in it.
    pub(crate) pages: PathBuf,
    /// Whether to serve the fixture pages.
    pub(crate) fixtures: bool,
    /// Whether this is the quick loop.
    pub(crate) quick: bool,
    /// Runs per subject.
    pub(crate) runs: usize,
    /// Timings shared by every run.
    pub(crate) timing: Timing,
    /// Rest between runs.
    pub(crate) rest: Duration,
    /// Whether to ask before starting.
    pub(crate) ask: bool,
}

impl Args {
    /// Resolves browsers and variants and fills in the mode's defaults.
    pub(crate) fn plan(&self) -> anyhow::Result<Plan> {
        let quick = self.quick;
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
        if let Some(dup) = duplicate(&subjects) {
            bail!("two runs are named {dup}. Give each variant its own name");
        }
        let fixtures = self.fixtures || quick;
        let interval = pick(self.interval, 5, 3).max(1);
        Ok(Plan {
            pages: self
                .pages
                .clone()
                .unwrap_or_else(|| default_pages(fixtures)),
            fixtures,
            quick,
            runs: self.runs.unwrap_or(if quick { 2 } else { 3 }),
            timing: Timing {
                settle: Duration::from_secs(pick(self.settle, 90, 30).max(interval)),
                interval: Duration::from_secs(interval),
                dwell: Duration::from_millis(pick(self.dwell, 2000, 1000)),
            },
            rest: Duration::from_secs(pick(self.rest, 10, 3)),
            // The quick loop runs in the background, so it asks only when another
            // browser, which takes focus, is in it.
            ask: !self.yes && !(quick && subjects.iter().all(|s| s.kind == Kind::Tandem)),
            subjects,
        })
    }

    fn default_browsers(&self) -> Vec<String> {
        if !self.browsers.is_empty() {
            self.browsers.clone()
        } else if self.quick || !self.variants.is_empty() {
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

fn default_pages(fixtures: bool) -> PathBuf {
    if fixtures {
        crate::fixtures::dir().join("pages.txt")
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/pages.txt")
    }
}

/// The URLs in a pages file, with `{port}` filled in when there is a fixture
/// server, skipping blank lines and `#` comments.
pub(crate) fn read_pages(path: &Path, port: Option<u16>) -> anyhow::Result<Vec<String>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let pages = parse_pages(&text);
    if let Some(bad) = pages.iter().find(|p| !p.starts_with("http")) {
        bail!("{}: not a URL: {bad}", path.display());
    }
    if pages.is_empty() {
        bail!("{}: no pages", path.display());
    }
    match port {
        Some(port) => Ok(pages
            .iter()
            .map(|p| p.replace(crate::fixtures::PORT, &port.to_string()))
            .collect()),
        None if pages.iter().any(|p| p.contains(crate::fixtures::PORT)) => {
            bail!("{}: pages use {{port}}, so pass --fixtures", path.display())
        }
        None => Ok(pages),
    }
}

/// The lines of a pages file that are not blank or `#` comments.
pub(crate) fn parse_pages(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_skip_comments_and_blanks() {
        let text = "# list\n\nhttps://a.example/\n  https://b.example/x  \n#https://c.example/\n";
        assert_eq!(
            parse_pages(text),
            ["https://a.example/", "https://b.example/x"]
        );
    }

    #[test]
    fn the_port_is_filled_in_only_with_a_server() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("p.txt");
        std::fs::write(&file, "http://a.localhost:{port}/a.html\n")?;
        assert_eq!(
            read_pages(&file, Some(80))?,
            ["http://a.localhost:80/a.html"]
        );
        assert!(read_pages(&file, None).is_err());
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
        };
        assert_eq!(duplicate(&[b("tandem"), b("lean")]), None);
        assert_eq!(
            duplicate(&[b("tandem"), b("lean"), b("tandem")]),
            Some("tandem")
        );
    }
}
