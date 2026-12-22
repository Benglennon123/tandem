//! Every event tandem can send, and the properties each one carries.
//!
//! The list is closed on purpose. An event holds only names we chose, counts and
//! error codes. It never holds a URL, a page title, a search, typed text, a file
//! path or anything a page showed. `docs/telemetry.md` lists the same events for
//! people reading the source. Keep the two in step.

#[cfg(test)]
mod allowlist;
mod names;

use serde_json::{Map, Value, json};

pub use names::{
    CLIENTS, Feature, Missing, NET_KINDS, Via, WAIT_BUCKETS, client_kind, net_kind, wait_bucket,
};

use crate::perf::{
    LOAD_PHASES, LastTool, Launch, LoadPhases, LoadSummary, PagesServed, Reloads, Resources,
    Responsiveness, SERVED_SOURCES,
};
use crate::usage::{Daily, Disk, Script};

/// Who did something: the human or one of their agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    /// The human at the keyboard.
    Human,
    /// An agent over MCP.
    Agent,
}

impl Actor {
    /// The word sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }
}

/// One thing that happened, in the words we send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The app started.
    AppStarted {
        /// True on the first launch of a profile.
        first_run: bool,
        /// How the run before ended: `clean`, `unclean` or `unknown`. The
        /// crash-free sessions rate counts these.
        previous_exit: &'static str,
    },
    /// The launch finished: Chromium ready, the window on screen, the active tab's
    /// first page in and the MCP socket bound or failed.
    AppLaunched(Launch),
    /// The app quit normally.
    AppQuit {
        /// Minutes since it started, rounded down.
        minutes: u64,
    },
    /// A chrome command ran, from a shortcut, the menu or the command bar.
    /// `command` is the command's name, such as `new_tab` or `split_right`.
    CommandUsed {
        /// The command's name.
        command: &'static str,
        /// How the human asked for it.
        via: Via,
    },
    /// The human used a feature that is not a chrome command, such as Glance.
    FeatureUsed {
        /// Which feature.
        feature: Feature,
        /// How the human asked for it.
        via: Via,
    },
    /// The human picked an item in a tab, folder, space or panel menu.
    TabMenuUsed {
        /// The item's name, such as `add_essential`, from `TabAction::name`.
        action: &'static str,
    },
    /// What the profile holds and how it is set, at most once a day.
    UsageDaily(Daily),
    /// How much disk tandem's folders take, at most once a day.
    DiskDaily(Disk),
    /// The human picked a result in the command bar. `outcome` is `switch_tab`,
    /// `open_tab`, `navigate`, `run` or `reopen`.
    CommandBarPicked {
        /// What the pick did.
        outcome: &'static str,
    },
    /// An agent connected over MCP. `client` is the name its MCP client gives.
    /// Only its bucket from [`CLIENTS`] is sent, never the name.
    AgentConnected {
        /// The MCP client's own name. Sent as its bucket.
        client: String,
        /// A random ID for this connection, new each time an agent connects.
        session: String,
    },
    /// An agent called an MCP tool.
    AgentToolCalled {
        /// The tool's name, such as `execute`.
        tool: String,
        /// False when the tool returned an error.
        ok: bool,
        /// What went wrong, from a fixed list such as `paused`. None when `ok`.
        error: Option<&'static str>,
        /// How long the call took, in milliseconds.
        duration_ms: u64,
        /// The connection's random ID, as on `agent_connected`.
        session: String,
        /// This call's place in the connection: 1 for the first call.
        call: u64,
    },
    /// An agent's `execute` run ended: the API calls it made and how it ended.
    AgentScriptRan(Script),
    /// An agent's request for the human ended.
    HumanRequestResolved {
        /// Who ended it: the human handing back, or the agent taking back.
        by: Actor,
        /// How long the request waited, in milliseconds. Sent as a bucket.
        wait_ms: u64,
    },
    /// A site wanted something tandem cannot do yet.
    MissingFeature {
        /// What it wanted.
        feature: Missing,
    },
    /// The human reopened a closed tab.
    TabReopened {
        /// How long after it closed, in milliseconds. Sent as a bucket.
        since_close_ms: u64,
    },
    /// Control of a tab moved between the human and an agent.
    ControlChanged {
        /// Who has the tab now.
        to: Actor,
        /// On a takeover, the agent's last tool call on the tab, if it made one.
        last_tool: Option<LastTool>,
    },
    /// Page load times since the last one, summed up. Sent with each resource
    /// sample, never once per page.
    PageLoads(LoadSummary),
    /// Where page load time went since the last one, by phase, from the pages'
    /// own timing. Sent with each resource sample, when anything loaded.
    LoadPhases(LoadPhases),
    /// How the pages the human waited on were served since the last one: loaded
    /// ahead, prerendered, prefetched, from a cache, under a frame, or over the
    /// network, with the wait on each. Sent with each resource sample, when any
    /// page was served.
    PagesServed(PagesServed),
    /// What tandem holds open and the memory it takes, now and then and on quit.
    ResourcesSampled(Resources),
    /// How responsive tandem was since the last one, summed up. Sent with each
    /// resource sample.
    ResponsivenessSampled(Responsiveness),
    /// What memory savings cost since the last one: reloads on coming back to an
    /// unloaded tab, back steps the cache missed, and the Mac's memory pressure.
    /// Sent with each resource sample, when anything happened.
    TabReloads(Reloads),
    /// A visible tab failed to load. `code` is Chromium's net error number.
    PageLoadFailed {
        /// The net error number.
        code: i32,
    },
    /// A visible tab's page process ended without being asked to. `status` is
    /// CEF's termination status: abnormal, killed, crashed, out of memory and so on.
    PageCrashed {
        /// CEF's termination status number.
        status: i32,
    },
    /// A visible tab's page stopped responding, sent once the hang ends.
    PageUnresponsive {
        /// How it ended, from [`HANG_ENDS`].
        ended: &'static str,
        /// How long the page was hung, in milliseconds. Sent as a bucket.
        wait_ms: u64,
    },
    /// The human changed a setting. `section` is the settings section, such as
    /// `appearance`. The new value is not sent.
    SettingChanged {
        /// The section that changed.
        section: &'static str,
    },
    /// The human got past a step of the first-run welcome, or left on it.
    WelcomeStep {
        /// The step, from [`WELCOME_STEPS`].
        step: &'static str,
        /// How it ended, from [`WELCOME_ENDS`].
        ended: &'static str,
    },
    /// The human pressed Connect on an agent app. Never its config or a path.
    AgentSetup {
        /// The app, from [`CLIENTS`].
        client: &'static str,
        /// How it went, from [`SETUP_OUTCOMES`].
        outcome: &'static str,
        /// Where they pressed it: `welcome` or `agents_page`.
        place: &'static str,
    },
    /// The human approved a tailor. Never its site, name or code.
    TailorSaved {
        /// `you` or `agent`: who wrote its code.
        made_by: &'static str,
        /// Whether it has JavaScript.
        has_js: bool,
    },
    /// An import from another browser finished. `browser` is its name.
    ImportFinished {
        /// The browser, such as `safari`.
        browser: &'static str,
    },
    /// A saved file was damaged at launch, and tandem fell back or started fresh.
    StoreRecovered {
        /// Which file: `session`, `settings` or `permissions`.
        store: &'static str,
        /// `backup`: the copy from the write before was used. `fresh`: nothing
        /// could be used, so it started empty. The damaged files are kept.
        outcome: &'static str,
    },
    /// Code logged an error. Only where it was logged is sent, never the message,
    /// which can hold an address or a path.
    ErrorLogged {
        /// The module that logged it, such as `tandem_shell::agents`.
        target: String,
        /// The source file and line.
        at: String,
    },
}

/// How a page hang can end: the page answered again, the human reloaded it,
/// chose to wait, or closed the tab.
pub const HANG_ENDS: [&str; 4] = ["recovered", "reloaded", "waited", "closed"];

/// How connecting an agent app can go: its config runs this tandem, tandem runs from a
/// disk image, tandem moved since it started, or the config could not be parsed, read or
/// written, or was changed by another app.
pub const SETUP_OUTCOMES: [&str; 6] = [
    "connected",
    "temporary_place",
    "app_moved",
    "config_unreadable",
    "config_io",
    "config_changed",
];

/// The steps of the first-run welcome.
pub const WELCOME_STEPS: [&str; 4] = ["import", "essentials", "agents", "default_browser"];

/// How a step of the welcome can end: the human did it, moved on without it, or left
/// the welcome there.
pub const WELCOME_ENDS: [&str; 3] = ["done", "passed", "left"];

/// Every event name, in the order of [`Event`]. A test checks each one has an
/// example in the allowlist tests and a row in `docs/telemetry.md`.
pub const NAMES: [&str; 32] = [
    "app_started",
    "app_launched",
    "app_quit",
    "command_used",
    "feature_used",
    "tab_menu_used",
    "usage_daily",
    "disk_daily",
    "command_bar_picked",
    "agent_connected",
    "agent_tool_called",
    "agent_script_ran",
    "human_request_resolved",
    "missing_feature",
    "tab_reopened",
    "control_changed",
    "page_loads",
    "load_phases",
    "pages_served",
    "resources_sampled",
    "responsiveness_sampled",
    "tab_reloads",
    "page_load_failed",
    "page_crashed",
    "page_unresponsive",
    "setting_changed",
    "welcome_step",
    "agent_setup",
    "tailor_saved",
    "import_finished",
    "store_recovered",
    "error_logged",
];

impl Event {
    /// The event name PostHog files it under.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::AppStarted { .. } => "app_started",
            Self::AppLaunched(_) => "app_launched",
            Self::AppQuit { .. } => "app_quit",
            Self::CommandUsed { .. } => "command_used",
            Self::CommandBarPicked { .. } => "command_bar_picked",
            Self::FeatureUsed { .. } => "feature_used",
            Self::TabMenuUsed { .. } => "tab_menu_used",
            Self::UsageDaily(_) => "usage_daily",
            Self::DiskDaily(_) => "disk_daily",
            Self::AgentScriptRan(_) => "agent_script_ran",
            Self::HumanRequestResolved { .. } => "human_request_resolved",
            Self::MissingFeature { .. } => "missing_feature",
            Self::TabReopened { .. } => "tab_reopened",
            Self::AgentConnected { .. } => "agent_connected",
            Self::AgentToolCalled { .. } => "agent_tool_called",
            Self::ControlChanged { .. } => "control_changed",
            Self::PageLoads(_) => "page_loads",
            Self::LoadPhases(_) => "load_phases",
            Self::PagesServed(_) => "pages_served",
            Self::ResourcesSampled(_) => "resources_sampled",
            Self::ResponsivenessSampled(_) => "responsiveness_sampled",
            Self::TabReloads(_) => "tab_reloads",
            Self::PageLoadFailed { .. } => "page_load_failed",
            Self::PageCrashed { .. } => "page_crashed",
            Self::PageUnresponsive { .. } => "page_unresponsive",
            Self::SettingChanged { .. } => "setting_changed",
            Self::WelcomeStep { .. } => "welcome_step",
            Self::AgentSetup { .. } => "agent_setup",
            Self::TailorSaved { .. } => "tailor_saved",
            Self::ImportFinished { .. } => "import_finished",
            Self::StoreRecovered { .. } => "store_recovered",
            Self::ErrorLogged { .. } => "error_logged",
        }
    }

    /// True for events about errors, which follow the crash report switch rather
    /// than the usage one.
    #[must_use]
    pub fn is_diagnostic(&self) -> bool {
        matches!(self, Self::ErrorLogged { .. } | Self::StoreRecovered { .. })
    }

    /// The event's own properties.
    #[must_use]
    pub fn properties(&self) -> Map<String, Value> {
        let value = match self {
            Self::AppStarted {
                first_run,
                previous_exit,
            } => json!({ "first_run": first_run, "previous_exit": previous_exit }),
            Self::StoreRecovered { store, outcome } => {
                json!({ "store": store, "outcome": outcome })
            }
            Self::AppLaunched(l) => launch(l),
            Self::AppQuit { minutes } => json!({ "minutes": minutes }),
            Self::CommandUsed { command, via } => {
                json!({ "command": command, "via": via.as_str() })
            }
            Self::FeatureUsed { feature, via } => {
                json!({ "feature": feature.as_str(), "via": via.as_str() })
            }
            Self::TabMenuUsed { action } => json!({ "action": action }),
            Self::UsageDaily(d) => daily(d),
            Self::DiskDaily(d) => json!({
                "total_mb": d.total,
                "profile_mb": d.profile,
                "http_cache_mb": d.http_cache,
                "code_cache_mb": d.code_cache,
                "spaces_mb": d.spaces,
                "components_mb": d.components,
                "other_mb": d.other,
            }),
            Self::AgentScriptRan(s) => script(s),
            Self::HumanRequestResolved { by, wait_ms } => {
                json!({ "by": by.as_str(), "wait": wait_bucket(*wait_ms) })
            }
            Self::MissingFeature { feature } => json!({ "feature": feature.as_str() }),
            Self::TabReopened { since_close_ms } => {
                json!({ "since_close": wait_bucket(*since_close_ms) })
            }
            Self::CommandBarPicked { outcome } => json!({ "outcome": outcome }),
            Self::AgentConnected { client, session } => json!({
                "client": client_kind(client),
                "agent_session": short_word(session),
            }),
            Self::AgentToolCalled {
                tool,
                ok,
                error,
                duration_ms,
                session,
                call,
            } => json!({
                "tool": short_word(tool),
                "ok": ok,
                "error": error,
                "duration_ms": duration_ms,
                "agent_session": short_word(session),
                "call": call,
            }),
            Self::ControlChanged { to, last_tool } => match last_tool {
                Some(last) if *to == Actor::Human => json!({
                    "to": to.as_str(),
                    "last_tool": short_word(&last.tool),
                    "last_tool_ago_ms": last.ago_ms,
                }),
                _ => json!({ "to": to.as_str() }),
            },
            Self::PageLoads(s) => json!({
                "loads": s.loads,
                "p50_ms": s.p50_ms,
                "p90_ms": s.p90_ms,
                "max_ms": s.max_ms,
                "under_1s": s.under_1s,
                "under_3s": s.under_3s,
                "under_10s": s.under_10s,
                "over_10s": s.over_10s,
            }),
            Self::LoadPhases(p) => load_phases(p),
            Self::PagesServed(p) => pages_served(p),
            Self::ResourcesSampled(r) => resources(r),
            Self::ResponsivenessSampled(r) => responsiveness(r),
            Self::TabReloads(r) => json!({
                "unloads_idle": r.unloads_idle,
                "unloads_pressure": r.unloads_pressure,
                "freed_mb_idle": r.freed_mb_idle,
                "freed_mb_pressure": r.freed_mb_pressure,
                "returns_idle": r.returns_idle,
                "returns_pressure": r.returns_pressure,
                "return_p50_ms": r.return_p50_ms,
                "return_p90_ms": r.return_p90_ms,
                "switches": r.switches,
                "steps": r.steps,
                "step_misses": r.step_misses,
                "step_miss_p50_ms": r.step_miss_p50_ms,
                "warn_minutes": r.warn_minutes,
                "critical_minutes": r.critical_minutes,
                "swapped_out_mb": r.swapped_out_mb,
            }),
            Self::PageLoadFailed { code } => json!({ "code": code, "kind": net_kind(*code) }),
            Self::PageCrashed { status } => json!({ "status": status }),
            Self::PageUnresponsive { ended, wait_ms } => {
                json!({ "ended": ended, "wait": wait_bucket(*wait_ms) })
            }
            Self::SettingChanged { section } => json!({ "section": section }),
            Self::WelcomeStep { step, ended } => json!({ "step": step, "ended": ended }),
            Self::AgentSetup {
                client,
                outcome,
                place,
            } => json!({ "client": client, "outcome": outcome, "place": place }),
            Self::TailorSaved { made_by, has_js } => {
                json!({ "made_by": made_by, "has_js": has_js })
            }
            Self::ImportFinished { browser } => json!({ "browser": browser }),
            Self::ErrorLogged { target, at } => {
                json!({ "target": target, "at": at, "crate": crate_of(target) })
            }
        };
        object(value)
    }
}

/// The crate a `tracing` target names, such as `tandem_shell` for
/// `tandem_shell::agents`.
fn crate_of(target: &str) -> &str {
    target.split("::").next().unwrap_or(target)
}

fn daily(d: &Daily) -> Value {
    let imported: Vec<&str> = d
        .imported_from
        .iter()
        .copied()
        .filter(|b| crate::usage::BROWSERS.contains(b))
        .collect();
    json!({
        "windows": d.windows,
        "tabs": d.tabs,
        "spaces": d.spaces,
        "essentials": d.essentials,
        "pinned": d.pinned,
        "folders": d.folders,
        "web_panels": d.web_panels,
        "tailors": d.tailors,
        "site_rules": d.site_rules,
        "default_browser": d.default_browser,
        "blocking": d.blocking,
        "archive_after_hours": d.archive_after_hours,
        "unload_idle": d.unload_idle,
        "imported_from": imported,
    })
}

fn script(s: &Script) -> Value {
    let mut v = json!({
        "agent_session": short_word(&s.session),
        "ok": s.ok,
        "error": s.error,
        "failed_op": s.failed_op,
        "duration_ms": s.duration_ms,
        "signed_in": s.signed_in,
        "calls": s.ops.iter().map(|(_, n)| u64::from(*n)).sum::<u64>(),
    });
    if let Value::Object(map) = &mut v {
        for (op, n) in &s.ops {
            map.insert(format!("op_{op}"), json!(n));
        }
    }
    v
}

/// The map inside a JSON object, with null values left out.
fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map.into_iter().filter(|(_, v)| !v.is_null()).collect(),
        _ => Map::new(),
    }
}

fn launch(l: &Launch) -> Value {
    json!({
        "launch_ms": l.launch_ms,
        "cef_ms": l.cef_ms,
        "window_ms": l.window_ms,
        "first_page_ms": l.first_page_ms,
        "first_page_failed": l.first_page_failed,
        "mcp_ms": l.mcp_ms,
        "restore_ms": l.restore_ms,
        "tabs": l.tabs,
        "spaces": l.spaces,
        "slow": l.slow,
    })
}

fn responsiveness(r: &Responsiveness) -> Value {
    let mut v = json!({
        "interactions": r.interactions,
        "instant_pct": r.instant_pct,
        "input_events": r.input_events,
        "slow_inputs": r.slow_inputs,
        "input_lag_p95_ms": r.input_lag_p95_ms,
        "actions": r.actions,
        "action_p50_ms": r.action_p50_ms,
        "action_p95_ms": r.action_p95_ms,
        "hangs": r.hangs,
        "hang_max_ms": r.hang_max_ms,
        "hangs_front": r.hangs_front,
        "hang_front_max_ms": r.hang_front_max_ms,
        "page_views": r.page_views,
    });
    if let Some(map) = v.as_object_mut() {
        for (place, n) in crate::perf::HANG_PLACES.iter().zip(r.hang_places) {
            map.insert(format!("hangs_{place}"), json!(n));
        }
        if let Some(inp) = r.inp_p75_ms {
            map.insert("inp_p75_ms".to_owned(), json!(inp));
        }
        if let Some(place) = r.hang_front_place {
            map.insert("hang_front_place".to_owned(), json!(place));
        }
        if let Some(module) = &r.hang_front_module {
            map.insert("hang_front_module".to_owned(), json!(module));
        }
    }
    v
}

fn load_phases(p: &LoadPhases) -> Value {
    let mut v = json!({
        "loads": p.loads,
        "reloads": p.reloads,
        "back_forward": p.back_forward,
        "prerendered": p.prerendered,
        "cached": p.cached,
    });
    if let Some(map) = v.as_object_mut() {
        for (name, phase) in LOAD_PHASES.iter().zip(p.phases) {
            if let Some((p50, p90)) = phase {
                map.insert(format!("{name}_p50_ms"), json!(p50));
                map.insert(format!("{name}_p90_ms"), json!(p90));
            }
        }
    }
    v
}

fn pages_served(p: &PagesServed) -> Value {
    let mut map = Map::new();
    map.insert("pages".to_owned(), json!(p.counts.iter().sum::<u64>()));
    for ((name, count), wait) in SERVED_SOURCES.iter().zip(p.counts).zip(p.waits) {
        map.insert((*name).to_owned(), json!(count));
        if let Some((p50, p90)) = wait {
            map.insert(format!("{name}_p50_ms"), json!(p50));
            map.insert(format!("{name}_p90_ms"), json!(p90));
        }
    }
    Value::Object(map)
}

fn resources(r: &Resources) -> Value {
    let mut value = json!({
        "reason": r.reason.as_str(),
        "windows": r.windows,
        "tabs": r.tabs,
        "loaded_tabs": r.loaded_tabs,
    });
    if let (Some(m), Value::Object(map)) = (r.memory, &mut value) {
        let memory = json!({
            "total_mb": m.total,
            "browser_mb": m.browser,
            "renderer_mb": m.renderer,
            "renderers": m.renderers,
            "gpu_mb": m.gpu,
            "utility_mb": m.utility,
            "other_mb": m.other,
        });
        if let Value::Object(memory) = memory {
            map.extend(memory);
        }
    }
    value
}

/// Keeps a name another program gave us to a short identifier: letters, digits,
/// `-`, `_` and `.`, at most 40 of them. Anything else becomes `-`.
fn short_word(s: &str) -> String {
    s.chars()
        .take(40)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::{MemoryMb, SampleReason};

    fn keys(e: &Event) -> Vec<String> {
        let mut keys: Vec<String> = e.properties().keys().cloned().collect();
        keys.sort();
        keys
    }

    fn tool_call(ok: bool, error: Option<&'static str>) -> Event {
        Event::AgentToolCalled {
            tool: "click".into(),
            ok,
            error,
            duration_ms: 42,
            session: "0b7c5d3e-1f2a-4c6b-9d8e-7f6a5b4c3d2e".into(),
            call: 3,
        }
    }

    #[test]
    fn client_names_are_cut_to_a_short_word() {
        let e = Event::AgentConnected {
            client: "Claude Code / me@example.com".into(),
            session: "s".into(),
        };
        assert_eq!(e.properties()["client"], "claude-code");
        let e = Event::AgentToolCalled {
            tool: "x".repeat(100),
            ok: true,
            error: None,
            duration_ms: 1,
            session: "s".into(),
            call: 1,
        };
        assert_eq!(e.properties()["tool"].as_str().map(str::len), Some(40));
    }

    #[test]
    fn a_tool_call_carries_its_session_place_and_time() {
        let ok = tool_call(true, None);
        assert_eq!(
            keys(&ok),
            ["agent_session", "call", "duration_ms", "ok", "tool"]
        );
        let p = ok.properties();
        assert_eq!(p["agent_session"], "0b7c5d3e-1f2a-4c6b-9d8e-7f6a5b4c3d2e");
        assert_eq!(
            (p["call"].as_u64(), p["duration_ms"].as_u64()),
            (Some(3), Some(42))
        );
        let failed = tool_call(false, Some("paused")).properties();
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["error"], "paused");
    }

    #[test]
    fn a_takeover_names_the_last_tool_and_a_hand_back_does_not() {
        let last = Some(LastTool {
            tool: "type_text".into(),
            ago_ms: 1500,
        });
        let human = Event::ControlChanged {
            to: Actor::Human,
            last_tool: last.clone(),
        };
        assert_eq!(keys(&human), ["last_tool", "last_tool_ago_ms", "to"]);
        assert_eq!(human.properties()["last_tool"], "type_text");
        assert_eq!(human.properties()["last_tool_ago_ms"], 1500);
        let agent = Event::ControlChanged {
            to: Actor::Agent,
            last_tool: last,
        };
        assert_eq!(keys(&agent), ["to"]);
        let quiet = Event::ControlChanged {
            to: Actor::Human,
            last_tool: None,
        };
        assert_eq!(quiet.properties()["to"], "human");
        assert_eq!(keys(&quiet), ["to"]);
    }

    #[test]
    fn launch_times_leave_out_phases_that_did_not_happen() {
        let mut l = Launch {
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
        };
        let full = Event::AppLaunched(l);
        assert_eq!(full.name(), "app_launched");
        assert_eq!(full.properties().len(), 10);
        assert_eq!(full.properties()["launch_ms"], 900);
        l.first_page_ms = None;
        l.mcp_ms = None;
        l.restore_ms = None;
        let fresh = Event::AppLaunched(l).properties();
        assert!(!fresh.contains_key("first_page_ms"));
        assert!(!fresh.contains_key("mcp_ms"));
        assert!(!fresh.contains_key("restore_ms"));
        assert_eq!(fresh.len(), 7);
    }

    #[test]
    fn a_resource_sample_has_counts_and_memory_in_mb() {
        let mut r = Resources {
            reason: SampleReason::Periodic,
            windows: 1,
            tabs: 12,
            loaded_tabs: 4,
            memory: Some(MemoryMb {
                total: 900,
                browser: 200,
                renderer: 500,
                renderers: 3,
                gpu: 100,
                utility: 80,
                other: 20,
            }),
        };
        let e = Event::ResourcesSampled(r);
        assert_eq!(e.name(), "resources_sampled");
        assert_eq!(
            keys(&e),
            [
                "browser_mb",
                "gpu_mb",
                "loaded_tabs",
                "other_mb",
                "reason",
                "renderer_mb",
                "renderers",
                "tabs",
                "total_mb",
                "utility_mb",
                "windows",
            ]
        );
        assert_eq!(e.properties()["reason"], "periodic");
        r.reason = SampleReason::Quit;
        r.memory = None;
        let e = Event::ResourcesSampled(r);
        assert_eq!(keys(&e), ["loaded_tabs", "reason", "tabs", "windows"]);
        assert_eq!(e.properties()["reason"], "quit");
    }

    #[test]
    fn responsiveness_is_counts_and_times_only() {
        let mut r = Responsiveness {
            interactions: 40,
            instant_pct: 95,
            ..Responsiveness::default()
        };
        let e = Event::ResponsivenessSampled(r.clone());
        assert_eq!(e.name(), "responsiveness_sampled");
        assert!(!keys(&e).contains(&"inp_p75_ms".to_owned()));
        assert!(!keys(&e).contains(&"hang_front_place".to_owned()));
        assert!(e.properties().values().all(Value::is_u64));
        assert_eq!(keys(&e).len(), 20);
        r.inp_p75_ms = Some(120);
        r.hang_places[1] = 2;
        r.hang_front_place = Some("tandem");
        r.hang_front_module = Some("tandem_ui_mac::mac::controller".into());
        let e = Event::ResponsivenessSampled(r);
        assert_eq!(e.properties()["inp_p75_ms"], 120);
        assert_eq!(e.properties()["hangs_tandem"], 2);
        assert_eq!(e.properties()["hang_front_place"], "tandem");
        assert_eq!(keys(&e).len(), 23);
    }

    #[test]
    fn tab_reloads_are_counts_and_times_only() {
        let e = Event::TabReloads(Reloads {
            unloads_idle: 4,
            freed_mb_idle: -3,
            returns_idle: 1,
            return_p50_ms: 900,
            ..Reloads::default()
        });
        assert_eq!(e.name(), "tab_reloads");
        assert_eq!(keys(&e).len(), 15);
        assert!(e.properties().values().all(|v| v.is_u64() || v.is_i64()));
        assert_eq!(Reloads::percentiles(vec![300, 100, 200]), (200, 300));
        assert_eq!(Reloads::percentiles(Vec::new()), (0, 0));
    }

    #[test]
    fn pages_served_send_every_count_and_only_the_waits_timed() {
        let mut p = PagesServed::default();
        p.counts[0] = 2;
        p.waits[0] = Some((0, 40));
        p.counts[5] = 1;
        p.counts[8] = 3;
        p.waits[8] = Some((900, 2100));
        let e = Event::PagesServed(p);
        assert_eq!(e.name(), "pages_served");
        assert!(e.properties().values().all(Value::is_u64));
        assert_eq!(e.properties()["pages"], 6);
        assert_eq!(e.properties()["ahead_commandbar_p90_ms"], 40);
        assert_eq!(e.properties()["cold_p50_ms"], 900);
        assert_eq!(e.properties()["prefetch"], 0);
        assert!(!keys(&e).contains(&"frame_p50_ms".to_owned()));
        assert_eq!(keys(&e).len(), 14);
    }

    #[test]
    fn load_phases_send_only_the_phases_timed() {
        let mut p = LoadPhases {
            loads: 4,
            prerendered: 1,
            ..LoadPhases::default()
        };
        p.phases[3] = Some((120, 400));
        p.phases[6] = Some((600, 1800));
        let e = Event::LoadPhases(p);
        assert_eq!(e.name(), "load_phases");
        assert!(e.properties().values().all(Value::is_u64));
        assert_eq!(e.properties()["server_p90_ms"], 400);
        assert_eq!(e.properties()["first_paint_p50_ms"], 600);
        assert!(!keys(&e).contains(&"dns_p50_ms".to_owned()));
        assert_eq!(keys(&e).len(), 9);
    }

    #[test]
    fn page_loads_are_counts_and_times_only() {
        let e = Event::PageLoads(LoadSummary {
            loads: 3,
            p50_ms: 800,
            p90_ms: 2000,
            max_ms: 2000,
            under_1s: 2,
            under_3s: 1,
            under_10s: 0,
            over_10s: 0,
        });
        assert_eq!(e.name(), "page_loads");
        assert_eq!(
            keys(&e),
            [
                "loads",
                "max_ms",
                "over_10s",
                "p50_ms",
                "p90_ms",
                "under_10s",
                "under_1s",
                "under_3s",
            ]
        );
        assert!(e.properties().values().all(Value::is_u64));
    }

    #[test]
    fn only_error_events_are_diagnostic() {
        let error = Event::ErrorLogged {
            target: "a".into(),
            at: "b".into(),
        };
        assert!(error.is_diagnostic());
        assert!(
            !Event::PageUnresponsive {
                ended: "recovered",
                wait_ms: 1
            }
            .is_diagnostic()
        );
        assert!(!tool_call(false, Some("engine_script")).is_diagnostic());
    }

    #[test]
    fn every_event_has_an_object_of_properties() {
        let events = [
            Event::AppStarted {
                first_run: true,
                previous_exit: "clean",
            },
            Event::StoreRecovered {
                store: "session",
                outcome: "backup",
            },
            Event::PageCrashed { status: 2 },
            Event::ControlChanged {
                to: Actor::Agent,
                last_tool: None,
            },
        ];
        for e in events {
            assert!(!e.name().is_empty());
            let _ = e.properties();
        }
    }
}
