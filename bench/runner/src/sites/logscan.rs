//! Reads what tandem logged while one site was open: console errors, requests the
//! blocker cancelled, a renderer that ended and a page that stopped responding.
//!
//! The suite runs tandem with `tandem::console=debug,tandem::adblock=trace`, so the app
//! logs each console error and each blocked request. Sites run one at a time, so the
//! lines written while a site was open belong to it.

use super::observe::{ConsoleError, Origin};

/// The most console errors kept per visit.
const MAX_CONSOLE: usize = 40;
/// The most blocked addresses kept per visit.
const MAX_BLOCKED: usize = 60;
/// The longest console message kept.
const MAX_TEXT: usize = 240;

/// What one stretch of the log says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogFacts {
    /// Console errors, each with who it is down to.
    pub console: Vec<ConsoleError>,
    /// How many console errors there were before the cap.
    pub console_total: usize,
    /// Addresses of blocked requests.
    pub blocked: Vec<String>,
    /// Whether a page's renderer ended.
    pub crashed: bool,
    /// Whether a page stopped responding.
    pub hung: bool,
    /// Permissions the page asked for: those tandem showed a prompt for, which no one
    /// answers here, and those it refused unasked, marked `refused`.
    pub asks: Vec<String>,
}

/// Reads `log`, a stretch of the app's log. Console errors count only from the first
/// browser the stretch created, the site's tab, so late errors from the tab before it
/// stay out.
pub fn scan(log: &str) -> LogFacts {
    let mut facts = LogFacts::default();
    let mut errors = Vec::new();
    let tab = log
        .lines()
        .find(|l| l.contains("embedded browser created"))
        .and_then(|l| field(l, "browser"));
    for line in log.lines() {
        if line.contains("tandem::adblock") && line.contains("request blocked") {
            if let Some(url) = field(line, "url")
                && facts.blocked.len() < MAX_BLOCKED
                && !facts.blocked.contains(&url)
            {
                facts.blocked.push(url);
            }
        } else if line.contains("tandem::console") && line.contains("console error") {
            if tab.is_some() && field(line, "browser") != tab {
                continue;
            }
            let source = field(line, "source").unwrap_or_default();
            let text = field(line, "text").unwrap_or_default();
            errors.push((source, text));
        } else if line.contains("prompt shown") && line.contains("kind=Permission(") {
            if tab.is_some() && field(line, "browser") != tab {
                continue;
            }
            for ask in prompt_asks(line) {
                push_new(&mut facts.asks, ask);
            }
        } else if line.contains("permission request denied") {
            let bits = field(line, "requested_permissions")
                .and_then(|b| b.parse().ok())
                .unwrap_or(0);
            for name in refused(bits) {
                push_new(&mut facts.asks, format!("{name} (refused)"));
            }
        } else if line.contains("page process ended") {
            facts.crashed = true;
        } else if line.contains("page not responding") {
            facts.hung = true;
        }
    }
    facts.console_total = errors.len();
    for (source, text) in errors {
        let origin = origin(&source, &text, &facts.blocked);
        let text: String = text.chars().take(MAX_TEXT).collect();
        let error = ConsoleError {
            origin,
            source,
            text,
        };
        if facts.console.len() < MAX_CONSOLE && !facts.console.contains(&error) {
            facts.console.push(error);
        }
    }
    facts
}

/// The permissions in a `prompt shown` line's `kind=Permission([Camera, Location])`,
/// in the names the Chrome recorder uses.
fn prompt_asks(line: &str) -> Vec<String> {
    let Some(start) = line.find("kind=Permission([") else {
        return Vec::new();
    };
    let rest = &line[start + "kind=Permission([".len()..];
    let list = rest.split(']').next().unwrap_or("");
    list.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p {
            "ScreenShare" => "screen".to_owned(),
            "LocalNetwork" => "local network".to_owned(),
            other => other.to_lowercase(),
        })
        .collect()
}

/// CEF's permission request bits tandem has no prompt for, so refuses without asking.
/// From `cef_permission_request_types_t`.
const REFUSED: [(u32, &str); 30] = [
    (1, "ar session"),
    (1 << 1, "camera pan tilt zoom"),
    (1 << 2, "camera"),
    (1 << 3, "captured surface control"),
    (1 << 4, "clipboard"),
    (1 << 5, "top level storage access"),
    (1 << 6, "disk quota"),
    (1 << 7, "local fonts"),
    (1 << 8, "location"),
    (1 << 9, "hand tracking"),
    (1 << 10, "identity provider"),
    (1 << 11, "idle detection"),
    (1 << 12, "microphone"),
    (1 << 13, "midi sysex"),
    (1 << 14, "multiple downloads"),
    (1 << 15, "notifications"),
    (1 << 16, "keyboard lock"),
    (1 << 17, "pointer lock"),
    (1 << 18, "protected media identifier"),
    (1 << 19, "register protocol handler"),
    (1 << 20, "storage access"),
    (1 << 21, "vr session"),
    (1 << 22, "web app installation"),
    (1 << 23, "window management"),
    (1 << 24, "file system access"),
    (1 << 25, "local network access"),
    (1 << 26, "local network"),
    (1 << 27, "loopback network"),
    (1 << 28, "sensors"),
    (1 << 29, "ambient login"),
];

/// The names of the bits in `bits`, and `other` for any CEF adds later.
fn refused(bits: u32) -> Vec<&'static str> {
    let mut out: Vec<&str> = REFUSED
        .iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    let known = REFUSED.iter().fold(0, |acc, (bit, _)| acc | bit);
    if bits & !known != 0 {
        out.push("other");
    }
    out
}

fn push_new(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Who a console error is down to. A request the blocker cancelled fails with
/// `ERR_BLOCKED_BY_CLIENT`, or names a blocked address. Script tandem runs in a page
/// has no source address. tandem's media watcher goes into every frame, and a
/// sandboxed `about:` frame refuses it with "Blocked script execution". Chrome on the
/// same sites logs none of those. The rest is the site's.
pub fn origin(source: &str, text: &str, blocked: &[String]) -> Origin {
    let names_blocked = |s: &str| {
        blocked
            .iter()
            .any(|b| !s.is_empty() && s.contains(b.as_str()))
    };
    if chromium_report(text) {
        // Chromium's own report on the page's policies. It has no source.
        Origin::Site
    } else if text.contains("ERR_BLOCKED_BY_CLIENT")
        || names_blocked(text)
        || blocked.iter().any(|b| b == source)
    {
        Origin::Blocking
    } else if source.is_empty() {
        Origin::Injected
    } else {
        Origin::Site
    }
}

/// Whether `text` is Chromium's own report on the page's headers or policies, which
/// carries no source address but is the site's. A report that script was refused,
/// which tandem's script could cause, is never one.
fn chromium_report(text: &str) -> bool {
    text.starts_with("Permissions policy violation")
        || text.starts_with("Error with Permissions-Policy header")
        || text.starts_with("Unrecognized feature:")
        || text.contains("report-only Content Security Policy")
}

/// The value of `key=` on a `tracing` line. A quoted value is read as Rust's `Debug`
/// writes a string. Others end at the next space.
pub fn field(line: &str, key: &str) -> Option<String> {
    let needle = format!(" {key}=");
    let start = line.find(&needle)? + needle.len();
    let rest = &line[start..];
    let Some(quoted) = rest.strip_prefix('"') else {
        return Some(rest.split(' ').next().unwrap_or("").to_owned());
    };
    let mut out = String::new();
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let code: String = chars
                        .by_ref()
                        .skip_while(|&c| c == '{')
                        .take_while(|&c| c != '}')
                        .collect();
                    if let Some(c) = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32) {
                        out.push(c);
                    }
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"2026-12-04T10:00:00.000001Z  INFO tandem_broker: tab opened agent=a tab=t1
2026-12-04T10:00:01.000001Z TRACE tandem::adblock: request blocked kind=script url=https://ads.example/gpt.js
2026-12-04T10:00:01.000002Z TRACE tandem::adblock: request blocked kind=script url=https://ads.example/gpt.js
2026-12-04T10:00:02.000001Z DEBUG tandem::console: console error browser=4 source="https://news.example/app.js" line=12 text="Uncaught TypeError: Cannot read properties of undefined (reading \"x\")"
2026-12-04T10:00:02.000002Z DEBUG tandem::console: console error browser=4 source="https://ads.example/gpt.js" line=0 text="Failed to load resource: net::ERR_BLOCKED_BY_CLIENT"
2026-12-04T10:00:02.000003Z DEBUG tandem::console: console error browser=4 source="" line=1 text="Uncaught SyntaxError: bad"
2026-12-04T10:00:03.000001Z  WARN tandem_engine_cef::embed::request: page process ended status=2 error_code=9 why=""
"#;

    #[test]
    fn permission_prompts_and_refusals_read_as_asks() {
        let log = r#"2026-12-13T10:00:00.000001Z  INFO tandem_engine_cef::embed::life_span: embedded browser created browser=7
2026-12-13T10:00:01.000001Z  INFO tandem_engine_cef::prompts: prompt shown id=1 browser=7 kind=Permission([Camera, Microphone])
2026-12-13T10:00:01.000002Z  INFO tandem_engine_cef::prompts: prompt shown id=2 browser=3 kind=Permission([Location])
2026-12-13T10:00:01.000003Z  INFO tandem_engine_cef::prompts: prompt shown id=3 browser=7 kind=Permission([ScreenShare])
2026-12-13T10:00:01.000004Z  INFO tandem_engine_cef::prompts: prompt shown id=4 browser=7 kind=Permission([LocalNetwork])
2026-12-13T10:00:02.000001Z  INFO tandem_engine_cef::prompts::handlers: permission request denied requested_permissions=1048576
"#;
        assert_eq!(
            scan(log).asks,
            vec![
                "camera",
                "microphone",
                "screen",
                "local network",
                "storage access (refused)"
            ]
        );
        assert_eq!(refused(1 << 17 | 1 << 31), vec!["pointer lock", "other"]);
    }

    #[test]
    fn a_stretch_of_log_reads() {
        let facts = scan(LOG);
        assert_eq!(facts.blocked, vec!["https://ads.example/gpt.js".to_owned()]);
        assert_eq!(facts.console_total, 3);
        let origins: Vec<_> = facts.console.iter().map(|c| c.origin).collect();
        assert_eq!(
            origins,
            vec![Origin::Site, Origin::Blocking, Origin::Injected]
        );
        assert!(facts.console[0].text.ends_with("(reading \"x\")"));
        assert!(facts.crashed);
        assert!(!facts.hung);
    }

    #[test]
    fn errors_from_the_tab_before_stay_out() {
        let log = r#"x INFO tandem_engine_cef::embed::life_span: embedded browser created browser=7
x DEBUG tandem::console: console error browser=6 source="https://old.example/a.js" line=1 text="late"
x DEBUG tandem::console: console error browser=7 source="https://new.example/a.js" line=1 text="mine"
x DEBUG tandem::console: console error browser=7 source="" line=0 text="Permissions policy violation: bluetooth is not allowed in this document."
"#;
        let facts = scan(log);
        let texts: Vec<_> = facts
            .console
            .iter()
            .map(|c| (c.text.as_str(), c.origin))
            .collect();
        assert_eq!(
            texts,
            vec![
                ("mine", Origin::Site),
                (
                    "Permissions policy violation: bluetooth is not allowed in this document.",
                    Origin::Site
                )
            ]
        );
    }

    #[test]
    fn quiet_logs_say_nothing() {
        assert_eq!(scan("nothing here\n"), LogFacts::default());
        assert!(scan("x WARN tandem::perf: page not responding what=hang\n").hung);
    }

    #[test]
    fn fields_read_quoted_and_bare() {
        let line = r#"x DEBUG t: m source="a \"b\" \u{e9}" line=3 text="""#;
        assert_eq!(field(line, "source").as_deref(), Some("a \"b\" é"));
        assert_eq!(field(line, "line").as_deref(), Some("3"));
        assert_eq!(field(line, "text").as_deref(), Some(""));
        assert_eq!(field(line, "nope"), None);
    }

    #[test]
    fn an_error_naming_a_blocked_address_is_down_to_blocking() {
        let blocked = vec!["https://cdn.example/lib.js".to_owned()];
        let text = "Uncaught Error: failed https://cdn.example/lib.js";
        assert_eq!(
            origin("https://site.example/a.js", text, &blocked),
            Origin::Blocking
        );
        assert_eq!(
            origin("https://site.example/a.js", "boom", &blocked),
            Origin::Site
        );
    }

    #[test]
    fn a_sites_script_refused_by_its_sandboxed_frame_is_the_sites() {
        let text = "Blocked script execution in 'about:blank' because the document's frame is sandboxed and the 'allow-scripts' permission is not set.";
        assert_eq!(origin("about:blank", text, &[]), Origin::Site);
        assert_eq!(
            origin("https://www.youtube.com/s/a.js", text, &[]),
            Origin::Site
        );
        let old: Origin = serde_json::from_str("\"refused\"").unwrap();
        assert_eq!(old, Origin::Site);
    }

    #[test]
    fn chromium_reports_on_the_pages_policies_are_the_sites() {
        for text in [
            "Error with Permissions-Policy header: Parse of permissions policy failed",
            "Unrecognized feature: 'interest-cohort'.",
            "Framing 'https://accounts.google.com/' violates the following report-only Content Security Policy directive",
        ] {
            assert_eq!(origin("", text, &[]), Origin::Site, "{text}");
        }
        let refused = "Refused to execute inline script because it violates the following Content Security Policy directive";
        assert_eq!(origin("", refused, &[]), Origin::Injected);
    }
}
