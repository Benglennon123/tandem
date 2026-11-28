//! Every event tandem can send, and the properties each one carries.
//!
//! The list is closed on purpose. An event holds only names we chose, counts and
//! error codes. It never holds a URL, a page title, a search, typed text, a file
//! path or anything a page showed. `docs/telemetry.md` lists the same events for
//! people reading the source. Keep the two in step.

use serde_json::{Map, Value, json};

/// Who did something: the human or one of their agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    /// The human at the keyboard.
    Human,
    /// An agent over MCP.
    Agent,
}

impl Actor {
    fn as_str(self) -> &'static str {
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
    },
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
    },
    /// The human picked a result in the command bar. `outcome` is `switch_tab`,
    /// `open_tab`, `navigate` or `run`.
    CommandBarPicked {
        /// What the pick did.
        outcome: &'static str,
    },
    /// An agent connected over MCP. `client` is the name its MCP client gives,
    /// such as `claude-code`, cut to a short word.
    AgentConnected {
        /// The MCP client's own name.
        client: String,
    },
    /// An agent called an MCP tool.
    AgentToolCalled {
        /// The tool's name, such as `navigate`.
        tool: String,
        /// False when the tool returned an error.
        ok: bool,
    },
    /// Control of a tab moved between the human and an agent.
    ControlChanged {
        /// Who has the tab now.
        to: Actor,
    },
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
    /// A visible tab's page stopped responding.
    PageUnresponsive,
    /// The human changed a setting. `section` is the settings section, such as
    /// `appearance`. The new value is not sent.
    SettingChanged {
        /// The section that changed.
        section: &'static str,
    },
    /// An import from another browser finished. `browser` is its name.
    ImportFinished {
        /// The browser, such as `safari`.
        browser: &'static str,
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

impl Event {
    /// The event name PostHog files it under.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::AppStarted { .. } => "app_started",
            Self::AppQuit { .. } => "app_quit",
            Self::CommandUsed { .. } => "command_used",
            Self::CommandBarPicked { .. } => "command_bar_picked",
            Self::AgentConnected { .. } => "agent_connected",
            Self::AgentToolCalled { .. } => "agent_tool_called",
            Self::ControlChanged { .. } => "control_changed",
            Self::PageLoadFailed { .. } => "page_load_failed",
            Self::PageCrashed { .. } => "page_crashed",
            Self::PageUnresponsive => "page_unresponsive",
            Self::SettingChanged { .. } => "setting_changed",
            Self::ImportFinished { .. } => "import_finished",
            Self::ErrorLogged { .. } => "error_logged",
        }
    }

    /// True for events about errors, which follow the crash report switch rather
    /// than the usage one.
    #[must_use]
    pub fn is_diagnostic(&self) -> bool {
        matches!(self, Self::ErrorLogged { .. })
    }

    /// The event's own properties.
    #[must_use]
    pub fn properties(&self) -> Map<String, Value> {
        let value = match self {
            Self::AppStarted { first_run } => json!({ "first_run": first_run }),
            Self::AppQuit { minutes } => json!({ "minutes": minutes }),
            Self::CommandUsed { command } => json!({ "command": command }),
            Self::CommandBarPicked { outcome } => json!({ "outcome": outcome }),
            Self::AgentConnected { client } => json!({ "client": short_word(client) }),
            Self::AgentToolCalled { tool, ok } => json!({ "tool": short_word(tool), "ok": ok }),
            Self::ControlChanged { to } => json!({ "to": to.as_str() }),
            Self::PageLoadFailed { code } => json!({ "code": code }),
            Self::PageCrashed { status } => json!({ "status": status }),
            Self::PageUnresponsive => json!({}),
            Self::SettingChanged { section } => json!({ "section": section }),
            Self::ImportFinished { browser } => json!({ "browser": browser }),
            Self::ErrorLogged { target, at } => json!({ "target": target, "at": at }),
        };
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }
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

    #[test]
    fn client_names_are_cut_to_a_short_word() {
        let e = Event::AgentConnected {
            client: "Claude Code / me@example.com".into(),
        };
        assert_eq!(e.properties()["client"], "claude-code---me-example.com");
        let long = "x".repeat(100);
        let e = Event::AgentToolCalled {
            tool: long,
            ok: true,
        };
        assert_eq!(e.properties()["tool"].as_str().map(str::len), Some(40));
    }

    #[test]
    fn only_error_events_are_diagnostic() {
        let error = Event::ErrorLogged {
            target: "a".into(),
            at: "b".into(),
        };
        assert!(error.is_diagnostic());
        assert!(!Event::PageUnresponsive.is_diagnostic());
    }

    #[test]
    fn every_event_has_an_object_of_properties() {
        let events = [
            Event::AppStarted { first_run: true },
            Event::PageCrashed { status: 2 },
            Event::ControlChanged { to: Actor::Agent },
        ];
        for e in events {
            assert!(!e.name().is_empty());
            let _ = e.properties();
        }
        assert_eq!(
            Event::ControlChanged { to: Actor::Human }.properties()["to"],
            "human"
        );
    }
}
