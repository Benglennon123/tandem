//! What the human allows, and where reports go.
//!
//! Two switches, both in Settings: usage, and crash and error reports. Either one
//! can be turned off at any time, and the change applies at once. `DO_NOT_TRACK=1`
//! or `TANDEM_TELEMETRY=off` in the environment turns both off whatever the
//! settings say.
//!
//! Only a release build made with `TANDEM_TELEMETRY_KEY` set sends anything. A
//! build from source without it, and every debug build, keeps events in the local
//! log only. So a fork never reports to us by accident.

/// Where PostHog takes events, unless the build names another host.
const DEFAULT_HOST: &str = "https://eu.i.posthog.com";

/// What the human allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Consent {
    /// Anonymous usage: which features are used, never what is on a page.
    pub usage: bool,
    /// Crash reports and where errors were logged.
    pub crash_reports: bool,
}

impl Consent {
    /// Nothing allowed.
    pub const NONE: Self = Self {
        usage: false,
        crash_reports: false,
    };

    /// This consent, with the environment's opt-out applied.
    #[must_use]
    pub fn with_env(self) -> Self {
        if env_opts_out(|k| std::env::var(k).ok()) {
            Self::NONE
        } else {
            self
        }
    }

    /// True when something may be recorded.
    #[must_use]
    pub fn any(self) -> bool {
        self.usage || self.crash_reports
    }
}

/// True when the environment asks for no telemetry. `get` reads one variable.
fn env_opts_out(get: impl Fn(&str) -> Option<String>) -> bool {
    let set = |k: &str| {
        get(k).is_some_and(|v| {
            let v = v.trim().to_ascii_lowercase();
            !v.is_empty() && v != "0" && v != "false"
        })
    };
    let off = |k: &str| {
        get(k).is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false"
            )
        })
    };
    set("DO_NOT_TRACK") || off("TANDEM_TELEMETRY")
}

/// Where events go, fixed when tandem was built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The PostHog project key. Write only: it can send events, not read them.
    pub key: String,
    /// The PostHog host, such as `https://eu.i.posthog.com`.
    pub host: String,
}

impl Endpoint {
    /// The endpoint this build was made with, or `None` when it sends nothing.
    #[must_use]
    pub fn built_in() -> Option<Self> {
        if cfg!(debug_assertions) {
            return None;
        }
        Self::from_parts(
            option_env!("TANDEM_TELEMETRY_KEY"),
            option_env!("TANDEM_TELEMETRY_HOST"),
        )
    }

    fn from_parts(key: Option<&str>, host: Option<&str>) -> Option<Self> {
        let key = key.map(str::trim).filter(|k| !k.is_empty())?;
        let host = host
            .map(str::trim)
            .filter(|h| h.starts_with("https://"))
            .unwrap_or(DEFAULT_HOST);
        Some(Self {
            key: key.to_owned(),
            host: host.trim_end_matches('/').to_owned(),
        })
    }

    /// The batch URL.
    #[must_use]
    pub fn batch_url(&self) -> String {
        format!("{}/batch/", self.host)
    }
}

/// Which kind of build sends: `release` for one `scripts/release/release-macos.sh`
/// made for people to use, `dev` for any other. Every event carries it, so the
/// maker's own builds never mix with the numbers from people trying tandem.
#[must_use]
pub fn channel() -> &'static str {
    channel_from(
        option_env!("TANDEM_TELEMETRY_CHANNEL"),
        cfg!(debug_assertions),
    )
}

fn channel_from(built: Option<&str>, debug: bool) -> &'static str {
    match built.map(str::trim) {
        Some("release") if !debug => "release",
        _ => "dev",
    }
}

/// True when this build can send reports at all.
#[must_use]
pub fn build_sends() -> bool {
    Endpoint::built_in().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |k| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
    }

    #[test]
    fn do_not_track_turns_everything_off() {
        assert!(env_opts_out(env(&[("DO_NOT_TRACK", "1")])));
        assert!(env_opts_out(env(&[("DO_NOT_TRACK", "yes")])));
        assert!(!env_opts_out(env(&[("DO_NOT_TRACK", "0")])));
        assert!(!env_opts_out(env(&[("DO_NOT_TRACK", "")])));
        assert!(env_opts_out(env(&[("TANDEM_TELEMETRY", "off")])));
        assert!(!env_opts_out(env(&[("TANDEM_TELEMETRY", "on")])));
        assert!(!env_opts_out(env(&[])));
    }

    #[test]
    fn no_key_means_no_endpoint() {
        assert_eq!(Endpoint::from_parts(None, None), None);
        assert_eq!(Endpoint::from_parts(Some("  "), None), None);
    }

    #[test]
    fn the_host_defaults_and_must_be_https() {
        let e = Endpoint::from_parts(Some("phc_x"), None);
        assert_eq!(
            e.map(|e| e.batch_url()).as_deref(),
            Some("https://eu.i.posthog.com/batch/")
        );
        let e = Endpoint::from_parts(Some("phc_x"), Some("http://evil.test"));
        assert_eq!(e.map(|e| e.host).as_deref(), Some(DEFAULT_HOST));
        let e = Endpoint::from_parts(Some("phc_x"), Some("https://ph.example.com/"));
        assert_eq!(e.map(|e| e.host).as_deref(), Some("https://ph.example.com"));
    }

    #[test]
    fn only_a_release_build_says_release() {
        assert_eq!(channel_from(Some("release"), false), "release");
        assert_eq!(channel_from(Some("release"), true), "dev");
        assert_eq!(channel_from(None, false), "dev");
        assert_eq!(channel_from(Some("beta"), false), "dev");
    }

    #[test]
    fn debug_builds_never_send() {
        if cfg!(debug_assertions) {
            assert!(!build_sends());
        }
    }
}
