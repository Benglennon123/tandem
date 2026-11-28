//! The browsers the benchmark knows, and how to start each on a fresh profile.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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
        Ok(Browser {
            name: lower,
            kind,
            version: plist_value(&app, "CFBundleShortVersionString").unwrap_or_else(|| "?".into()),
            app,
        })
    }

    /// The executable inside the bundle.
    pub(crate) fn executable(&self) -> anyhow::Result<PathBuf> {
        let name = plist_value(&self.app, "CFBundleExecutable")
            .with_context(|| format!("no executable in {}", self.app.display()))?;
        Ok(self.app.join("Contents/MacOS").join(name))
    }

    /// A command that starts the browser on a fresh profile in `dir` with one tab
    /// per URL. Its own process is the root of the tree to measure. Each tab is to
    /// be on screen for `dwell`: tandem paces its launch tabs itself, and a
    /// Chromium browser opens DevTools on `devtools` for [`crate::visit`].
    pub(crate) fn command(
        &self,
        dir: &Path,
        urls: &[String],
        dwell: Duration,
        devtools: Option<u16>,
    ) -> anyhow::Result<Command> {
        let mut cmd = Command::new(self.executable()?);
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
                cmd.env("TANDEM_PROFILE", &profile)
                    .env("TANDEM_CEF_CACHE", dir.join("cef"))
                    .env("TANDEM_SOCKET", dir.join("t.sock"))
                    .env("TANDEM_LAUNCH_TAB_GAP_MS", dwell.as_millis().to_string())
                    .env_remove("TANDEM_CHROMIUM_SWITCHES")
                    .env_remove("TANDEM_DEV_SHARED");
            }
            Kind::Chromium => {
                cmd.arg(format!("--user-data-dir={}", dir.display()))
                    .args(["--no-first-run", "--no-default-browser-check"])
                    // tandem sets this too, so neither asks for the keychain.
                    .arg("--use-mock-keychain");
                if let Some(port) = devtools {
                    cmd.arg(format!("--remote-debugging-port={port}"));
                }
            }
            Kind::Gecko => {
                std::fs::write(dir.join("user.js"), GECKO_PREFS).context("writing user.js")?;
                cmd.arg("-no-remote").arg("-profile").arg(dir);
            }
        }
        cmd.args(urls)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Ok(cmd)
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

/// Gecko bundles carry `plugin-container.app`. Everything else is Chromium.
fn detect(app: &Path) -> Kind {
    if app.join("Contents/MacOS/plugin-container.app").exists() {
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
    fn a_missing_tandem_bundle_is_named() {
        let err = Browser::resolve("tandem", Path::new("/nowhere/t.app")).err();
        assert!(err.is_some_and(|e| e.to_string().contains("/nowhere/t.app")));
    }
}
