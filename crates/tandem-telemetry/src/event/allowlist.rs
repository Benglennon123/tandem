//! The strings an event may send, by event and property. Test only.
//!
//! An event is mostly counts, times and switches. Where it sends a string, the
//! string comes from a closed list or is a name the code chose. The tests below
//! build one of every event and fail on any string property this list does not
//! name, so a new string has to be added here, in review, on purpose.

use super::names::{CLIENTS, Feature, Missing, NET_KINDS, Via, WAIT_BUCKETS};
use crate::usage::{BROWSERS, SCRIPT_ERRORS};

/// What a string property may hold.
#[derive(Debug, Clone)]
pub(crate) enum Allowed {
    /// One of these words.
    Words(Vec<&'static str>),
    /// A name the code chose, such as a command's: lowercase letters, digits
    /// and `_`, `-` or `.`, at most 40.
    CodeName,
    /// A random ID tandem made, such as an agent session's.
    RandomId,
    /// A Rust module path, such as `tandem_shell::agents`.
    Module,
    /// A source file in the repo and a line, such as `crates/a/src/b.rs:3`.
    SourceLine,
}

/// Every string property any event sends: event, property, what it may hold.
pub(crate) fn strings_allowed() -> Vec<(&'static str, &'static str, Allowed)> {
    let via: Vec<&str> = Via::ALL.iter().map(|v| v.as_str()).collect();
    let words = |w: &[&'static str]| Allowed::Words(w.to_vec());
    vec![
        (
            "app_started",
            "previous_exit",
            words(&["clean", "unclean", "unknown"]),
        ),
        ("command_used", "command", Allowed::CodeName),
        ("command_used", "via", Allowed::Words(via.clone())),
        (
            "feature_used",
            "feature",
            Allowed::Words(Feature::ALL.iter().map(|f| f.as_str()).collect()),
        ),
        ("feature_used", "via", Allowed::Words(via.clone())),
        ("tab_menu_used", "action", Allowed::CodeName),
        ("usage_daily", "imported_from", words(&BROWSERS)),
        (
            "command_bar_picked",
            "outcome",
            words(&[
                "switch_tab",
                "open_tab",
                "open_background",
                "navigate",
                "run",
                "reopen",
            ]),
        ),
        ("agent_connected", "client", words(&CLIENTS)),
        ("welcome_step", "step", words(&super::WELCOME_STEPS)),
        ("welcome_step", "ended", words(&super::WELCOME_ENDS)),
        ("agent_setup", "client", words(&CLIENTS)),
        ("agent_setup", "outcome", words(&super::SETUP_OUTCOMES)),
        ("agent_setup", "place", words(&["welcome", "agents_page"])),
        ("agent_connected", "agent_session", Allowed::RandomId),
        ("agent_tool_called", "tool", Allowed::CodeName),
        ("agent_tool_called", "error", Allowed::CodeName),
        ("agent_tool_called", "agent_session", Allowed::RandomId),
        ("agent_script_ran", "agent_session", Allowed::RandomId),
        ("agent_script_ran", "error", words(&SCRIPT_ERRORS)),
        ("agent_script_ran", "failed_op", Allowed::CodeName),
        ("human_request_resolved", "by", words(&["human", "agent"])),
        ("human_request_resolved", "wait", words(&WAIT_BUCKETS)),
        (
            "missing_feature",
            "feature",
            Allowed::Words(Missing::ALL.iter().map(|m| m.as_str()).collect()),
        ),
        ("tab_reopened", "since_close", words(&WAIT_BUCKETS)),
        ("control_changed", "to", words(&["human", "agent"])),
        ("control_changed", "last_tool", Allowed::CodeName),
        ("page_load_failed", "kind", words(&NET_KINDS)),
        (
            "responsiveness_sampled",
            "hang_front_place",
            words(&crate::perf::HANG_PLACES),
        ),
        (
            "responsiveness_sampled",
            "hang_front_module",
            Allowed::Module,
        ),
        ("page_unresponsive", "ended", words(&super::HANG_ENDS)),
        ("page_unresponsive", "wait", words(&WAIT_BUCKETS)),
        ("resources_sampled", "reason", words(&["periodic", "quit"])),
        ("setting_changed", "section", Allowed::CodeName),
        ("tailor_saved", "made_by", words(&["you", "agent"])),
        ("import_finished", "browser", words(&BROWSERS)),
        (
            "store_recovered",
            "store",
            words(&["session", "settings", "permissions"]),
        ),
        ("store_recovered", "outcome", words(&["backup", "fresh"])),
        ("error_logged", "target", Allowed::Module),
        ("error_logged", "crate", Allowed::Module),
        ("error_logged", "at", Allowed::SourceLine),
    ]
}

/// What `property` of `event` may hold, if it may hold a string at all.
pub(crate) fn allowed(event: &str, property: &str) -> Option<Allowed> {
    strings_allowed()
        .into_iter()
        .find(|(e, p, _)| *e == event && *p == property)
        .map(|(_, _, a)| a)
}

/// True when `value` is something `allowed` lets through.
pub(crate) fn fits(allowed: &Allowed, value: &str) -> bool {
    let short = !value.is_empty() && value.len() <= 40;
    match allowed {
        Allowed::Words(words) => words.contains(&value),
        Allowed::CodeName => {
            short
                && value
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.".contains(c))
        }
        Allowed::RandomId => short && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
        Allowed::Module => {
            value.len() <= 120
                && value
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_:".contains(c))
        }
        Allowed::SourceLine => {
            let Some((file, line)) = value.rsplit_once(':') else {
                return false;
            };
            line.parse::<u32>().is_ok()
                && file.ends_with(".rs")
                && !file.starts_with('/')
                && !file.contains("..")
                && !file.contains("Users")
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::super::{Actor, Event};
    use super::*;
    use crate::perf::{
        LastTool, Launch, LoadPhases, LoadSummary, MemoryMb, PagesServed, Reloads, Resources,
        Responsiveness, SampleReason,
    };
    use crate::usage::{Daily, Disk, Script};

    /// One of every event, filled in. A new variant must be added here, or
    /// `every_event_has_an_example` fails.
    fn examples() -> Vec<Event> {
        vec![
            Event::AppStarted {
                first_run: true,
                previous_exit: "clean",
            },
            Event::AppLaunched(Launch {
                launch_ms: 900,
                cef_ms: 300,
                window_ms: 500,
                first_page_ms: Some(900),
                first_page_failed: false,
                mcp_ms: Some(400),
                restore_ms: Some(20),
                tabs: 7,
                spaces: 2,
                slow: false,
            }),
            Event::AppQuit { minutes: 3 },
            Event::CommandUsed {
                command: "new_tab",
                via: Via::Keyboard,
            },
            Event::FeatureUsed {
                feature: Feature::GlanceOpened,
                via: Via::Mouse,
            },
            Event::TabMenuUsed {
                action: "add_essential",
            },
            Event::UsageDaily(Daily {
                windows: 1,
                tabs: 9,
                spaces: 2,
                essentials: 3,
                pinned: 4,
                folders: 1,
                web_panels: 1,
                tailors: 0,
                site_rules: 2,
                default_browser: Some(true),
                blocking: true,
                archive_after_hours: Some(24),
                unload_idle: true,
                imported_from: vec!["arc", "safari"],
            }),
            Event::DiskDaily(Disk {
                total: 2400,
                profile: 30,
                http_cache: 1200,
                code_cache: 300,
                spaces: 150,
                components: 480,
                other: 240,
            }),
            Event::CommandBarPicked {
                outcome: "switch_tab",
            },
            Event::AgentConnected {
                client: "Claude Code".into(),
                session: "0b7c5d3e-1f2a-4c6b-9d8e-7f6a5b4c3d2e".into(),
            },
            Event::AgentToolCalled {
                tool: "execute".into(),
                ok: false,
                error: Some("tool_error"),
                duration_ms: 42,
                session: "0b7c5d3e".into(),
                call: 3,
            },
            Event::AgentScriptRan(Script {
                session: "0b7c5d3e".into(),
                ok: false,
                error: Some("api"),
                failed_op: Some("click"),
                duration_ms: 900,
                ops: vec![("openTab", 1), ("click", 2)],
                signed_in: Some(true),
            }),
            Event::HumanRequestResolved {
                by: Actor::Human,
                wait_ms: 30_000,
            },
            Event::MissingFeature {
                feature: Missing::Drm,
            },
            Event::TabReopened {
                since_close_ms: 4000,
            },
            Event::ControlChanged {
                to: Actor::Human,
                last_tool: Some(LastTool {
                    tool: "execute".into(),
                    ago_ms: 10,
                }),
            },
            Event::PageLoads(LoadSummary {
                loads: 1,
                p50_ms: 1,
                p90_ms: 1,
                max_ms: 1,
                under_1s: 1,
                under_3s: 0,
                under_10s: 0,
                over_10s: 0,
            }),
            Event::ResourcesSampled(Resources {
                reason: SampleReason::Periodic,
                windows: 1,
                tabs: 2,
                loaded_tabs: 1,
                memory: Some(MemoryMb {
                    total: 1,
                    browser: 1,
                    renderer: 1,
                    renderers: 1,
                    gpu: 1,
                    utility: 1,
                    other: 1,
                }),
            }),
            Event::ResponsivenessSampled(Responsiveness {
                inp_p75_ms: Some(80),
                hang_front_place: Some("tandem"),
                hang_front_module: Some("tandem_ui_mac::mac::controller".into()),
                ..Responsiveness::default()
            }),
            Event::TabReloads(Reloads::default()),
            Event::LoadPhases(LoadPhases::default()),
            Event::PagesServed(PagesServed::default()),
            Event::PageLoadFailed { code: -105 },
            Event::PageCrashed { status: 2 },
            Event::PageUnresponsive {
                ended: "reloaded",
                wait_ms: 12_000,
            },
            Event::SettingChanged {
                section: "appearance",
            },
            Event::WelcomeStep {
                step: "import",
                ended: "done",
            },
            Event::AgentSetup {
                client: "claude-code",
                outcome: "connected",
                place: "welcome",
            },
            Event::TailorSaved {
                made_by: "you",
                has_js: false,
            },
            Event::ImportFinished { browser: "zen" },
            Event::StoreRecovered {
                store: "session",
                outcome: "backup",
            },
            Event::ErrorLogged {
                target: "tandem_shell::agents".into(),
                at: "apps/tandem-shell/src/agents.rs:40".into(),
            },
        ]
    }

    /// Every string in `value`, with arrays opened.
    fn strings(value: &Value) -> Vec<&str> {
        match value {
            Value::String(s) => vec![s.as_str()],
            Value::Array(items) => items.iter().flat_map(strings).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn every_string_an_event_sends_is_on_the_allowlist() {
        for event in examples() {
            let name = event.name();
            for (key, value) in event.properties() {
                assert!(
                    !matches!(value, Value::Object(_)),
                    "{name}.{key} is an object"
                );
                let found = strings(&value);
                if found.is_empty() {
                    continue;
                }
                let Some(rule) = allowed(name, &key) else {
                    panic!("{name}.{key} sends a string and is not in allowlist::strings_allowed");
                };
                for s in found {
                    assert!(fits(&rule, s), "{name}.{key} = {s:?} does not fit {rule:?}");
                }
            }
        }
    }

    #[test]
    fn every_event_has_an_example() {
        let mut names: Vec<&str> = examples().iter().map(Event::name).collect();
        names.sort_unstable();
        names.dedup();
        let mut all: Vec<&str> = super::super::NAMES.to_vec();
        all.sort_unstable();
        assert_eq!(names, all, "add the new event to examples()");
    }

    #[test]
    fn every_event_is_in_the_docs() {
        let docs = include_str!("../../../../docs/telemetry.md");
        for name in super::super::NAMES {
            assert!(
                docs.contains(&format!("`{name}`")),
                "docs/telemetry.md has no row for {name}"
            );
        }
    }

    #[test]
    fn the_allowlist_rejects_what_it_should() {
        assert!(!fits(&Allowed::CodeName, "https://example.com"));
        assert!(!fits(&Allowed::CodeName, "Jane Doe"));
        assert!(!fits(&Allowed::CodeName, ""));
        assert!(!fits(&Allowed::RandomId, "jane@example.com"));
        assert!(!fits(&Allowed::SourceLine, "/Users/jane/src/a.rs:3"));
        assert!(fits(&Allowed::SourceLine, "crates/a/src/b.rs:3"));
        assert!(!fits(&Allowed::Module, "https://a"));
        assert!(!fits(&Allowed::Words(vec!["mouse"]), "tap"));
    }

    #[test]
    fn a_hostile_client_name_never_leaves() {
        let e = Event::AgentConnected {
            client: "https://evil.example/jane@example.com".into(),
            session: "s".into(),
        };
        assert_eq!(e.properties()["client"], "other");
    }
}
