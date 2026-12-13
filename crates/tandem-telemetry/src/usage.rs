//! The plain data behind the usage summaries: what a profile holds once a day,
//! and what one agent script did.
//!
//! Counts, switches and names from closed lists only. Never a site, a title or
//! what a script said.

/// What the human's tandem holds and how it is set, once a day. The counts say
/// whether a feature is in use at all, which a one-off click cannot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Daily {
    /// Open windows.
    pub windows: u32,
    /// Open tabs, every space.
    pub tabs: u32,
    /// Spaces.
    pub spaces: u32,
    /// Essentials tiles.
    pub essentials: u32,
    /// Pinned tabs, every space.
    pub pinned: u32,
    /// Folders, every space.
    pub folders: u32,
    /// Web panels.
    pub web_panels: u32,
    /// Tailors kept.
    pub tailors: u32,
    /// Site rules for agents.
    pub site_rules: u32,
    /// Whether tandem is the Mac's default browser. None when it cannot be read.
    pub default_browser: Option<bool>,
    /// Whether ad and tracker blocking is on.
    pub blocking: bool,
    /// Hours before an untouched tab is archived. None when archiving is off.
    pub archive_after_hours: Option<u32>,
    /// Whether idle tabs unload.
    pub unload_idle: bool,
    /// Browsers ever imported from, such as `safari`.
    pub imported_from: Vec<&'static str>,
}

/// How much disk tandem's own folders take, once a day, in whole MB. The parts
/// do not overlap, so they add up to `total`. Sizes only, never a path or a name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Disk {
    /// Everything below.
    pub total: u32,
    /// tandem's own profile: history, pictures, memory, settings and so on.
    pub profile: u32,
    /// Chromium's HTTP cache for the main profile.
    pub http_cache: u32,
    /// Chromium's compiled script cache for the main profile.
    pub code_cache: u32,
    /// The cookies, caches and storage of named spaces' profiles.
    pub spaces: u32,
    /// Parts Chromium downloads by itself, such as speech models and Widevine.
    pub components: u32,
    /// The rest of Chromium's folders: cookies, storage, GPU caches and so on.
    pub other: u32,
}

/// The browsers an import can come from.
pub const BROWSERS: [&str; 6] = ["safari", "chrome", "arc", "brave", "zen", "firefox"];

/// How one agent `execute` run went: which API calls it made and how it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    /// The connection's random ID, as on `agent_connected`.
    pub session: String,
    /// True when the script returned a value.
    pub ok: bool,
    /// How it failed, from [`SCRIPT_ERRORS`]. None when `ok`.
    pub error: Option<&'static str>,
    /// The API call that threw, when one did. A name from the code mode API.
    pub failed_op: Option<&'static str>,
    /// How long the run took, in milliseconds.
    pub duration_ms: u64,
    /// The API calls it made, by name from the code mode API, with counts.
    pub ops: Vec<(&'static str, u32)>,
    /// Whether the agent's tab looked signed in when the run ended, judged from its
    /// cookies on the Mac. None when it could not be told. Never the site.
    pub signed_in: Option<bool>,
}

/// The ways a script can fail.
pub const SCRIPT_ERRORS: [&str; 9] = [
    "api",
    "timeout",
    "memory",
    "stopped",
    "syntax",
    "type",
    "reference",
    "thrown",
    "other",
];

/// How a script failed, from its error message, as one of [`SCRIPT_ERRORS`].
/// `ops` are the API's call names: a message that starts with one of them
/// came from that call, and the second value names it.
#[must_use]
pub fn script_error(message: &str, ops: &[&'static str]) -> (&'static str, Option<&'static str>) {
    let m = message.trim_start();
    let bare = m
        .trim_start_matches("Uncaught ")
        .trim_start_matches("Error: ");
    if let Some(op) = ops.iter().find(|op| {
        bare.strip_prefix(**op)
            .is_some_and(|rest| rest.starts_with(':'))
    }) {
        return ("api", Some(*op));
    }
    let kind = if m.starts_with("time limit") {
        "timeout"
    } else if m.starts_with("memory limit") {
        "memory"
    } else if m.starts_with("the run was stopped") {
        "stopped"
    } else if m.starts_with("SyntaxError") {
        "syntax"
    } else if m.starts_with("TypeError") {
        "type"
    } else if m.starts_with("ReferenceError") {
        "reference"
    } else if m.starts_with("Error") || m.starts_with("Uncaught") {
        "thrown"
    } else {
        "other"
    };
    (kind, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPS: [&str; 3] = ["click", "clickAll", "navigate"];

    #[test]
    fn script_errors_have_a_kind_and_never_the_message() {
        assert_eq!(
            script_error("click: tab 3 is paused", &OPS),
            ("api", Some("click"))
        );
        assert_eq!(
            script_error("navigate: timed out", &OPS).1,
            Some("navigate")
        );
        assert_eq!(
            script_error("Error: click: no such ref, at line 3", &OPS),
            ("api", Some("click"))
        );
        assert_eq!(
            script_error("time limit of 60 s reached", &OPS).0,
            "timeout"
        );
        assert_eq!(script_error("memory limit of 128 MB", &OPS).0, "memory");
        assert_eq!(script_error("SyntaxError: bad", &OPS).0, "syntax");
        assert_eq!(script_error("TypeError: x is undefined", &OPS).0, "type");
        assert_eq!(script_error("ReferenceError: y", &OPS).0, "reference");
        assert_eq!(script_error("Error: my own", &OPS).0, "thrown");
        assert_eq!(
            script_error("clicked https://a.test", &OPS),
            ("other", None)
        );
        for m in ["", "x", "click", "the run was stopped"] {
            assert!(SCRIPT_ERRORS.contains(&script_error(m, &OPS).0));
        }
    }
}
