//! The browsers the benchmark knows, and how to start each on a fresh profile.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, bail};

use crate::open::Driver;
use crate::schedule::Schedule;

/// How a browser is started, which decides its profile and first-run flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A tandem bundle.
    Tandem,
    /// Chrome, Brave, Edge, Vivaldi, Helium and other Chromium browsers.
    Chromium,
    /// Ardia: Chromium inside a window and tabs of its own, driven through its
    /// `ardia` command.
    Ardia,
    /// Firefox and Zen.
    Gecko,
}

/// One browser to measure.
#[derive(Debug, Clone)]
pub struct Browser {
    /// The name given on the command line, such as `chrome`.
    pub name: String,
    /// How it starts.
    pub kind: Kind,
    /// The `.app` bundle.
    pub app: PathBuf,
    /// Its version from the bundle, or `?`.
    pub version: String,
    /// Extra Chromium switches for a tandem variant, passed as
    /// `TANDEM_CHROMIUM_SWITCHES`. `None` runs tandem as it ships.
    pub switches: Option<String>,
    /// Extra environment for a tandem variant, as `NAME=value`, such as
    /// `TANDEM_MEMORY_PRESSURE=warn`.
    pub env: Vec<String>,
}

/// Keeps the front tab of a covered window visible. The benchmarks launch in the
/// background, so a window can open behind the human's, and Chromium hides the
/// page of a covered window. With the browser in front, as a person uses it, the
/// front tab is visible. Every Chromium browser gets it, tandem included.
pub const OCCLUDED_SWITCH: &str = "--disable-backgrounding-occluded-windows";

/// The variable that passes Chromium switches to tandem.
const SWITCHES_ENV: &str = "TANDEM_CHROMIUM_SWITCHES";

/// What to start a browser with: its environment and its arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    /// Environment variables, as `NAME=value`.
    pub env: Vec<String>,
    /// Command-line arguments.
    pub args: Vec<String>,
    /// How the window shows.
    pub show: Show,
}

/// How a launched browser's window shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Show {
    /// On screen but without taking focus, as `open -g`. The human keeps working.
    #[default]
    Background,
    /// Hidden and without focus, as `open -g -j`. Never on screen.
    Hidden,
    /// In front and focused, for benchmarks a hidden or unfocused window would
    /// throttle. Takes the screen, so only the human runs it.
    Front,
}

impl Launch {
    /// Drops [`OCCLUDED_SWITCH`], so a minimized or covered window counts as
    /// hidden, as each browser does by default.
    pub fn let_windows_hide(&mut self) {
        self.args.retain(|a| a != OCCLUDED_SWITCH);
        for var in &mut self.env {
            if let Some(switches) = var.strip_prefix(&format!("{SWITCHES_ENV}=")) {
                let kept: Vec<&str> = switches
                    .split_whitespace()
                    .filter(|s| *s != OCCLUDED_SWITCH)
                    .collect();
                *var = format!("{SWITCHES_ENV}={}", kept.join(" "));
            }
        }
        self.env.retain(|v| v != &format!("{SWITCHES_ENV}="));
    }
}

/// Names the benchmark knows, with their bundle in /Applications.
const PRESETS: [(&str, Kind, &str); 9] = [
    ("chrome", Kind::Chromium, "Google Chrome.app"),
    ("brave", Kind::Chromium, "Brave Browser.app"),
    ("edge", Kind::Chromium, "Microsoft Edge.app"),
    ("vivaldi", Kind::Chromium, "Vivaldi.app"),
    ("chromium", Kind::Chromium, "Chromium.app"),
    ("helium", Kind::Chromium, "Helium.app"),
    ("ardia", Kind::Ardia, "Ardia.app"),
    ("firefox", Kind::Gecko, "Firefox.app"),
    ("zen", Kind::Gecko, "Zen.app"),
];

/// Browsers the benchmark cannot start on a fresh profile, and why.
const UNSUPPORTED: [(&str, &str); 3] = [
    (
        "safari",
        "Safari has no separate profile to start, and runs its pages outside its own process tree",
    ),
    (
        "arc",
        "Arc no longer takes new signups, so a fresh profile stops at its sign in and opens \
         no tab, even with --onboarding-force-complete. It also keeps its data in its own \
         folder whatever --user-data-dir says. Checked on GitHub's runner in December 2026",
    ),
    (
        "orion",
        "Orion runs its pages in WebKit services outside its own process tree",
    ),
];

impl Browser {
    /// Finds a browser by preset name, `tandem`, or a path to an `.app` bundle.
    pub fn resolve(spec: &str, tandem_app: &Path) -> anyhow::Result<Browser> {
        let lower = spec.to_lowercase();
        if let Some((_, why)) = UNSUPPORTED.iter().find(|(n, _)| *n == lower) {
            bail!("{spec} is not supported: {why}");
        }
        let (kind, app) = if lower == "tandem" {
            (Kind::Tandem, tandem_app.to_path_buf())
        } else if let Some((_, kind, bundle)) = PRESETS.iter().find(|(n, ..)| *n == lower) {
            (*kind, Path::new("/Applications").join(bundle))
        } else if spec.ends_with(".app") {
            let app = PathBuf::from(spec);
            (detect(&app), app)
        } else {
            let known: Vec<&str> = PRESETS.iter().map(|(n, ..)| *n).collect();
            bail!(
                "unknown browser {spec}. Use tandem, {}, or a path to an .app",
                known.join(", ")
            );
        };
        let app = app.canonicalize().unwrap_or(app);
        if !app.is_dir() {
            let hint = if kind == Kind::Tandem {
                ". Build it with `just bundle-shell --release`, or pass --tandem-app"
            } else {
                ""
            };
            bail!("{spec}: {} not found{hint}", app.display());
        }
        // A bundle given by path goes by its file name, such as `tandem-shell`.
        let name = if spec.ends_with(".app") {
            app.file_stem()
                .map_or(lower, |s| s.to_string_lossy().to_lowercase())
        } else {
            lower
        };
        Ok(Browser {
            name,
            kind,
            version: plist_value(&app, "CFBundleShortVersionString").unwrap_or_else(|| "?".into()),
            app,
            switches: None,
            env: Vec::new(),
        })
    }

    /// The executable inside the bundle.
    pub fn executable(&self) -> anyhow::Result<PathBuf> {
        let name = plist_value(&self.app, "CFBundleExecutable")
            .with_context(|| format!("no executable in {}", self.app.display()))?;
        Ok(self.app.join("Contents/MacOS").join(name))
    }

    /// The main process's name, as the process list shows it.
    pub fn process_name(&self) -> anyhow::Result<String> {
        let exe = self.executable()?;
        exe.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .with_context(|| format!("{} has no name", exe.display()))
    }

    /// How to start the browser on a fresh profile in `dir`. tandem gets every
    /// URL and paces the tabs after the first by the schedule itself. Other browsers get
    /// the first URL and their remote control on `driver`'s port, and
    /// [`crate::open`] opens the rest. A Chromium browser driven over DevTools and
    /// Ardia get no URL: [`crate::open`] opens every tab.
    pub fn launch(
        &self,
        dir: &Path,
        urls: &[String],
        schedule: &Schedule,
        driver: Option<&Driver>,
    ) -> anyhow::Result<Launch> {
        let mut launch = Launch::default();
        match self.kind {
            Kind::Tandem => {
                let profile = dir.join("profile");
                std::fs::create_dir_all(&profile).context("creating the tandem profile")?;
                // Skip the first-run welcome, which would cover the window. On
                // fixture pages, ad blocking is off: their ads are local frames on
                // `ads.localhost` and `tracker.localhost`, which tandem's lists
                // block and no other browser does by default, so tandem would
                // load less than the rest.
                std::fs::write(profile.join("settings.json"), tandem_settings(urls))
                    .context("writing tandem settings")?;
                let gaps: Vec<String> = schedule
                    .gaps()
                    .iter()
                    .map(|g| g.as_millis().to_string())
                    .collect();
                launch.env = vec![
                    format!("TANDEM_PROFILE={}", profile.display()),
                    format!("TANDEM_CEF_CACHE={}", dir.join("cef").display()),
                    format!("TANDEM_SOCKET={}", dir.join("t.sock").display()),
                    format!("TANDEM_LAUNCH_TAB_GAP_MS={}", gaps.join(",")),
                    // Launched in the background, tandem would free its caches
                    // while tabs are still opening, as if the person had left.
                    // A person browses with it in front, so it acts as in front
                    // until the idle phase, like every other browser.
                    format!("TANDEM_BENCH_FRONT_SECS={}", schedule.idle_starts()),
                    format!("TANDEM_BENCH_WINDOW={}x{}", WINDOW.0, WINDOW.1),
                    // Show the window without taking focus from the human.
                    "TANDEM_LAUNCH_BACKGROUND=1".into(),
                    "TANDEM_TELEMETRY=off".into(),
                    // Kept samples name each renderer's sites. Read back at the end.
                    format!(
                        "TANDEM_MEMORY_SAMPLE_SECS={}",
                        schedule.interval.as_secs().max(1)
                    ),
                ];
                // Launch Services starts the app with a clean environment, so the
                // switches are only the ones set here and a variant's. tandem runs
                // Chromium, so it gets the occluded window switch the other
                // Chromium browsers get.
                let switches = match &self.switches {
                    Some(variant) => format!("{OCCLUDED_SWITCH} {variant}"),
                    None => OCCLUDED_SWITCH.to_owned(),
                };
                launch.env.push(format!("{SWITCHES_ENV}={switches}"));
                launch.env.extend(self.env.iter().cloned());
                launch.args.extend(urls.iter().cloned());
            }
            Kind::Chromium => {
                launch.args = vec![
                    format!("--user-data-dir={}", dir.display()),
                    "--no-first-run".into(),
                    "--no-default-browser-check".into(),
                    // tandem sets this too, so neither asks for the keychain.
                    "--use-mock-keychain".into(),
                    format!("--window-size={},{}", WINDOW.0, WINDOW.1),
                    // Launched in the background, the window opens behind the
                    // human's and Chromium counts it as covered. Then every tab
                    // opened after the first stays visible behind the front one,
                    // keeps painting and holds its tiles and display buffers on
                    // the GPU. A person browses with the browser in front, where
                    // only the front tab is visible. tandem always shows only its
                    // front tab to Chromium, so this makes the two alike.
                    OCCLUDED_SWITCH.into(),
                ];
                match driver {
                    // Chromium activates itself as it shows its first window, even
                    // when `open -g -j` starts it, and takes focus from the human.
                    // So it starts with no window, and [`crate::open`] opens one
                    // over DevTools that shows without activating.
                    Some(Driver::Devtools(port)) => launch.args.extend([
                        format!("--remote-debugging-port={port}"),
                        "--no-startup-window".into(),
                    ]),
                    _ => launch.args.extend(urls.first().cloned()),
                }
            }
            Kind::Ardia => {
                // Ardia keeps everything in its data folder, and ignores
                // `--user-data-dir`. A folder other than its own counts as
                // scratch, which uses a mock keychain. It gets no URL: Ardia
                // puts a launch URL in Little Ardia, so [`crate::open`] opens the
                // first in the main window too. It also gets no
                // `OCCLUDED_SWITCH`: Ardia hides a tab behind the front one by
                // covering it, so with the switch every tab stays visible.
                // Without it, only the front tab is visible, even when its window
                // is covered or hidden. Ardia sizes its own window, so
                // [`crate::open`] sets it to `WINDOW` once it answers. Its
                // control socket, which the `ardia` command needs, opens only
                // with "Let programs control Ardia" on, off on a fresh data folder
                // since 0.2.50. A person turns it on to use the command.
                let config = dir.join("config");
                std::fs::create_dir_all(&config).context("creating Ardia's config folder")?;
                std::fs::write(config.join("config.json"), ARDIA_CONFIG)
                    .context("writing Ardia's config.json")?;
                launch.args = vec![
                    "--data-dir".into(),
                    dir.display().to_string(),
                    "--no-onboarding".into(),
                ];
            }
            Kind::Gecko => {
                std::fs::write(dir.join("user.js"), GECKO_PREFS).context("writing user.js")?;
                std::fs::write(dir.join("xulstore.json"), gecko_window())
                    .context("writing xulstore.json")?;
                launch.args = vec![
                    "-no-remote".into(),
                    "-profile".into(),
                    dir.display().to_string(),
                ];
                if let Some(Driver::Bidi(port)) = driver {
                    launch.args.push(format!("--remote-debugging-port={port}"));
                }
                launch.args.extend(urls.first().cloned());
            }
        }
        Ok(launch)
    }
}

/// tandem's first settings: the welcome shown, and ad blocking off when every
/// page is a local fixture.
fn tandem_settings(urls: &[String]) -> &'static str {
    let fixtures = !urls.is_empty() && urls.iter().all(|u| u.contains(".localhost:"));
    if fixtures {
        r#"{"version":1,"welcome":{"shown":true},"blocking":{"ads_and_trackers":false}}"#
    } else {
        r#"{"version":1,"welcome":{"shown":true}}"#
    }
}

/// Ardia's settings for a fresh data folder: programs such as the `ardia`
/// command may control it.
const ARDIA_CONFIG: &str = r#"{"cliControl":true}"#;

/// Every browser's window, in points. tandem gets it as `TANDEM_BENCH_WINDOW`,
/// Chromium browsers as `--window-size`, Firefox and Zen through
/// `xulstore.json`, Ardia through its `windows.setFrame`. Window size sets how much each page paints, so all get the
/// same. It fits the smallest MacBook screen.
pub const WINDOW: (u32, u32) = (1280, 820);

/// The main window's saved size, which Firefox and Zen read on start.
fn gecko_window() -> String {
    format!(
        r#"{{"chrome://browser/content/browser.xhtml":{{"main-window":{{"width":"{}","height":"{}","sizemode":"normal"}}}}}}"#,
        WINDOW.0, WINDOW.1
    )
}

/// Firefox and Zen prefs that skip first-run pages and prompts. Remote control
/// would otherwise switch on its automation prefs, which change how Firefox
/// behaves, so it keeps the prefs Firefox ships with. Firefox opens its terms of
/// use in a modal on a fresh profile. While it is open no other tab can come to
/// the front, so the first tab would stay in front and the rest never paint. A
/// person accepts it once, so the benchmark skips it.
const GECKO_PREFS: &str = r#"user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("startup.homepage_welcome_url", "");
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("datareporting.policy.firstRunURL", "");
user_pref("browser.tabs.warnOnClose", false);
user_pref("remote.prefs.recommended", false);
user_pref("termsofuse.bypassNotification", true);
"#;

/// tandem bundles carry `tandem-mcp`, Gecko bundles `plugin-container.app` and
/// Ardia its AppleScript dictionary. Everything else is Chromium.
fn detect(app: &Path) -> Kind {
    if app.join("Contents/MacOS/tandem-mcp").exists() {
        Kind::Tandem
    } else if app.join("Contents/MacOS/plugin-container.app").exists() {
        Kind::Gecko
    } else if app.join("Contents/Resources/Ardia.sdef").exists() {
        Kind::Ardia
    } else {
        Kind::Chromium
    }
}

/// A string from the bundle's Info.plist.
fn plist_value(app: &Path, key: &str) -> Option<String> {
    let out = Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    let value = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn unsupported_browsers_say_why() {
        let err = Browser::resolve("Safari", Path::new("/nowhere")).err();
        assert!(err.is_some_and(|e| e.to_string().contains("process tree")));
    }

    #[test]
    fn unknown_names_list_the_presets() {
        let err = Browser::resolve("netscape", Path::new("/nowhere")).err();
        assert!(err.is_some_and(|e| e.to_string().contains("chrome, brave")));
    }

    #[test]
    fn a_tandem_bundle_by_path_is_tandem() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let app = dir.path().join("old-tandem.app");
        std::fs::create_dir_all(app.join("Contents/MacOS"))?;
        std::fs::write(app.join("Contents/MacOS/tandem-mcp"), "")?;
        let browser = Browser::resolve(&app.display().to_string(), Path::new("/nowhere"))?;
        assert_eq!(
            (browser.kind, browser.name.as_str()),
            (Kind::Tandem, "old-tandem")
        );
        Ok(())
    }

    #[test]
    fn other_browsers_start_on_the_first_url_with_remote_control() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let urls = [
            "http://a.localhost:1/".to_owned(),
            "http://b.localhost:1/".to_owned(),
        ];
        let browser = |kind| Browser {
            name: "x".into(),
            kind,
            app: "/x.app".into(),
            version: "1".into(),
            switches: None,
            env: Vec::new(),
        };
        let schedule = Schedule {
            dwell: Duration::from_secs(1),
            steps: vec![2],
            hold: Duration::from_secs(1),
            idle: Vec::new(),
            interval: Duration::from_secs(1),
        };
        let chrome = browser(Kind::Chromium).launch(
            dir.path(),
            &urls,
            &schedule,
            Some(&Driver::Devtools(9)),
        )?;
        assert!(chrome.args.contains(&"--window-size=1280,820".to_owned()));
        assert!(
            chrome
                .args
                .contains(&"--disable-backgrounding-occluded-windows".to_owned())
        );
        assert!(
            chrome
                .args
                .contains(&"--remote-debugging-port=9".to_owned())
        );
        // Driven over DevTools, Chrome starts with no window and no URL.
        assert!(chrome.args.contains(&"--no-startup-window".to_owned()));
        assert!(!chrome.args.iter().any(|a| urls.contains(a)));
        let firefox =
            browser(Kind::Gecko).launch(dir.path(), &urls, &schedule, Some(&Driver::Bidi(8)))?;
        let xul: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("xulstore.json"))?)?;
        assert_eq!(
            xul["chrome://browser/content/browser.xhtml"]["main-window"]["width"],
            "1280"
        );
        assert!(
            firefox
                .args
                .contains(&"--remote-debugging-port=8".to_owned())
        );
        assert_eq!(firefox.args.last(), urls.first());
        let prefs = std::fs::read_to_string(dir.path().join("user.js"))?;
        assert!(prefs.contains("remote.prefs.recommended"));
        assert!(prefs.contains(r#"user_pref("termsofuse.bypassNotification", true);"#));
        Ok(())
    }

    #[test]
    fn ardia_starts_on_its_own_data_folder_without_a_url() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let ardia = Browser {
            name: "ardia".into(),
            kind: Kind::Ardia,
            app: "/Ardia.app".into(),
            version: "1".into(),
            switches: None,
            env: Vec::new(),
        };
        let schedule = Schedule {
            dwell: Duration::from_secs(1),
            steps: vec![1],
            hold: Duration::from_secs(1),
            idle: Vec::new(),
            interval: Duration::from_secs(1),
        };
        let urls = ["http://a.localhost:1/".to_owned()];
        let driver = Driver::Ardia(dir.path().to_path_buf());
        let launch = ardia.launch(dir.path(), &urls, &schedule, Some(&driver))?;
        assert_eq!(
            launch.args,
            [
                "--data-dir".to_owned(),
                dir.path().display().to_string(),
                "--no-onboarding".to_owned()
            ]
        );
        assert!(!launch.args.iter().any(|a| a == OCCLUDED_SWITCH));
        Ok(())
    }

    #[test]
    fn ardia_and_helium_are_presets_and_ardia_is_found_by_path() -> anyhow::Result<()> {
        for (name, kind, bundle) in [
            ("ardia", Kind::Ardia, "Ardia.app"),
            ("helium", Kind::Chromium, "Helium.app"),
        ] {
            assert!(PRESETS.contains(&(name, kind, bundle)));
        }
        let dir = tempfile::tempdir()?;
        let app = dir.path().join("Ardia Nightly.app");
        std::fs::create_dir_all(app.join("Contents/Resources"))?;
        std::fs::write(app.join("Contents/Resources/Ardia.sdef"), "")?;
        assert_eq!(detect(&app), Kind::Ardia);
        Ok(())
    }

    #[test]
    fn variants_pass_their_switches_and_never_the_shells() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut browser = Browser {
            name: "lean".into(),
            kind: Kind::Tandem,
            app: "/t.app".into(),
            version: "1".into(),
            switches: None,
            env: Vec::new(),
        };
        let urls = [
            "http://a.localhost:1/".to_owned(),
            "http://b.localhost:1/".to_owned(),
        ];
        let schedule = Schedule {
            dwell: Duration::from_millis(500),
            steps: vec![1, 2],
            hold: Duration::from_millis(59_500),
            idle: vec![Duration::from_secs(600)],
            interval: Duration::from_secs(5),
        };
        let mut plain = browser.launch(dir.path(), &urls, &schedule, None)?;
        assert!(plain.env.contains(
            &"TANDEM_CHROMIUM_SWITCHES=--disable-backgrounding-occluded-windows".to_owned()
        ));
        assert!(
            plain
                .env
                .contains(&"TANDEM_LAUNCH_TAB_GAP_MS=60000".to_owned())
        );
        assert!(
            plain
                .env
                .contains(&"TANDEM_BENCH_WINDOW=1280x820".to_owned())
        );
        // In front until the second step's hold ends, at 0.5 + 59.5 + 0.5 + 59.5 s.
        assert!(
            plain
                .env
                .contains(&"TANDEM_BENCH_FRONT_SECS=120".to_owned())
        );
        assert_eq!(plain.args, urls);
        plain.let_windows_hide();
        assert!(
            !plain
                .env
                .iter()
                .any(|e| e.starts_with("TANDEM_CHROMIUM_SWITCHES"))
        );
        browser.switches = Some("--a --b=c".into());
        let mut lean = browser.launch(dir.path(), &urls, &schedule, None)?;
        assert!(
            lean.env.contains(
                &"TANDEM_CHROMIUM_SWITCHES=--disable-backgrounding-occluded-windows --a --b=c"
                    .to_owned()
            )
        );
        lean.let_windows_hide();
        assert!(
            lean.env
                .contains(&"TANDEM_CHROMIUM_SWITCHES=--a --b=c".to_owned())
        );
        browser.env = vec!["TANDEM_MEMORY_PRESSURE=warn".into()];
        let squeezed = browser.launch(dir.path(), &urls, &schedule, None)?;
        assert!(
            squeezed
                .env
                .contains(&"TANDEM_MEMORY_PRESSURE=warn".to_owned())
        );
        Ok(())
    }

    #[test]
    fn tandem_blocks_no_fixture_ads_but_keeps_blocking_on_live_sites() {
        let fixture = ["http://news.localhost:81/feed.html".to_owned()];
        let live = ["https://example.com/".to_owned()];
        assert!(tandem_settings(&fixture).contains(r#""ads_and_trackers":false"#));
        assert!(!tandem_settings(&live).contains("blocking"));
    }

    #[test]
    fn a_missing_tandem_bundle_is_named() {
        let err = Browser::resolve("tandem", Path::new("/nowhere/t.app")).err();
        assert!(err.is_some_and(|e| e.to_string().contains("/nowhere/t.app")));
    }
}
