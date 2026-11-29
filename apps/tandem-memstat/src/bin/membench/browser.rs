//! The browsers the benchmark knows, and how to start each on a fresh profile.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context as _, bail};

/// How a browser is started, which decides its profile and first-run flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A tandem bundle.
    Tandem,
    /// Chrome, Brave, Edge, Vivaldi and other Chromium browsers.
    Chromium,
    /// Firefox and Zen.
    Gecko,
}

/// One browser to measure.
#[derive(Debug, Clone)]
pub(crate) struct Browser {
    /// The name given on the command line, such as `chrome`.
    pub(crate) name: String,
    /// How it starts.
    pub(crate) kind: Kind,
    /// The `.app` bundle.
    pub(crate) app: PathBuf,
    /// Its version from the bundle, or `?`.
    pub(crate) version: String,
    /// Extra Chromium switches for a tandem variant, passed as
    /// `TANDEM_CHROMIUM_SWITCHES`. `None` runs tandem as it ships.
    pub(crate) switches: Option<String>,
}

/// What to start a browser with: its environment and its arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Launch {
    /// Environment variables, as `NAME=value`.
    pub(crate) env: Vec<String>,
    /// Command-line arguments.
    pub(crate) args: Vec<String>,
}

/// Names the benchmark knows, with their bundle in /Applications.
const PRESETS: [(&str, Kind, &str); 7] = [
    ("chrome", Kind::Chromium, "Google Chrome.app"),
    ("brave", Kind::Chromium, "Brave Browser.app"),
    ("edge", Kind::Chromium, "Microsoft Edge.app"),
    ("vivaldi", Kind::Chromium, "Vivaldi.app"),
    ("chromium", Kind::Chromium, "Chromium.app"),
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
        "Arc cannot start on a separate profile next to the Arc you use",
    ),
    (
        "orion",
        "Orion runs its pages in WebKit services outside its own process tree",
    ),
];

impl Browser {
    /// Finds a browser by preset name, `tandem`, or a path to an `.app` bundle.
    pub(crate) fn resolve(spec: &str, tandem_app: &Path) -> anyhow::Result<Browser> {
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
        })
    }

    /// The executable inside the bundle.
    pub(crate) fn executable(&self) -> anyhow::Result<PathBuf> {
        let name = plist_value(&self.app, "CFBundleExecutable")
            .with_context(|| format!("no executable in {}", self.app.display()))?;
        Ok(self.app.join("Contents/MacOS").join(name))
    }

    /// The main process's name, as the process list shows it.
    pub(crate) fn process_name(&self) -> anyhow::Result<String> {
        let exe = self.executable()?;
        exe.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .with_context(|| format!("{} has no name", exe.display()))
    }

    /// How to start the browser on a fresh profile in `dir` with one tab per URL.
    /// Each tab is to be on screen for `dwell`: tandem paces its launch tabs
    /// itself, and a Chromium browser opens DevTools on `devtools` for
    /// [`crate::visit`].
    pub(crate) fn launch(
        &self,
        dir: &Path,
        urls: &[String],
        dwell: Duration,
        devtools: Option<u16>,
    ) -> anyhow::Result<Launch> {
        let mut launch = Launch::default();
        match self.kind {
            Kind::Tandem => {
                let profile = dir.join("profile");
                std::fs::create_dir_all(&profile).context("creating the tandem profile")?;
                // Skip the first-run welcome, which would cover the window.
                std::fs::write(
                    profile.join("settings.json"),
                    r#"{"version":1,"welcome":{"shown":true}}"#,
                )
                .context("writing tandem settings")?;
                launch.env = vec![
                    format!("TANDEM_PROFILE={}", profile.display()),
                    format!("TANDEM_CEF_CACHE={}", dir.join("cef").display()),
                    format!("TANDEM_SOCKET={}", dir.join("t.sock").display()),
                    format!("TANDEM_LAUNCH_TAB_GAP_MS={}", dwell.as_millis()),
                    // Show the window without taking focus from the human.
                    "TANDEM_LAUNCH_BACKGROUND=1".into(),
                    "TANDEM_TELEMETRY=off".into(),
                ];
                // Launch Services starts the app with a clean environment, so the
                // switches are only there when a variant sets them.
                if let Some(switches) = &self.switches {
                    launch
                        .env
                        .push(format!("TANDEM_CHROMIUM_SWITCHES={switches}"));
                }
            }
            Kind::Chromium => {
                launch.args = vec![
                    format!("--user-data-dir={}", dir.display()),
                    "--no-first-run".into(),
                    "--no-default-browser-check".into(),
                    // tandem sets this too, so neither asks for the keychain.
                    "--use-mock-keychain".into(),
                ];
                if let Some(port) = devtools {
                    launch.args.push(format!("--remote-debugging-port={port}"));
                }
            }
            Kind::Gecko => {
                std::fs::write(dir.join("user.js"), GECKO_PREFS).context("writing user.js")?;
                launch.args = vec![
                    "-no-remote".into(),
                    "-profile".into(),
                    dir.display().to_string(),
                ];
            }
        }
        launch.args.extend(urls.iter().cloned());
        Ok(launch)
    }
}

/// Firefox and Zen prefs that skip first-run pages and prompts.
const GECKO_PREFS: &str = r#"user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("startup.homepage_welcome_url", "");
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("datareporting.policy.firstRunURL", "");
user_pref("browser.tabs.warnOnClose", false);
"#;

/// tandem bundles carry `tandem-mcp` and Gecko bundles `plugin-container.app`.
/// Everything else is Chromium.
fn detect(app: &Path) -> Kind {
    if app.join("Contents/MacOS/tandem-mcp").exists() {
        Kind::Tandem
    } else if app.join("Contents/MacOS/plugin-container.app").exists() {
        Kind::Gecko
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
    fn variants_pass_their_switches_and_never_the_shells() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut browser = Browser {
            name: "lean".into(),
            kind: Kind::Tandem,
            app: "/t.app".into(),
            version: "1".into(),
            switches: None,
        };
        let urls = ["http://a.localhost:1/".to_owned()];
        let plain = browser.launch(dir.path(), &urls, Duration::from_millis(500), None)?;
        assert!(
            !plain
                .env
                .iter()
                .any(|e| e.starts_with("TANDEM_CHROMIUM_SWITCHES"))
        );
        assert!(
            plain
                .env
                .contains(&"TANDEM_LAUNCH_TAB_GAP_MS=500".to_owned())
        );
        assert_eq!(plain.args, urls);
        browser.switches = Some("--a --b=c".into());
        let lean = browser.launch(dir.path(), &urls, Duration::from_millis(500), None)?;
        assert!(
            lean.env
                .contains(&"TANDEM_CHROMIUM_SWITCHES=--a --b=c".to_owned())
        );
        Ok(())
    }

    #[test]
    fn a_missing_tandem_bundle_is_named() {
        let err = Browser::resolve("tandem", Path::new("/nowhere/t.app")).err();
        assert!(err.is_some_and(|e| e.to_string().contains("/nowhere/t.app")));
    }
}
