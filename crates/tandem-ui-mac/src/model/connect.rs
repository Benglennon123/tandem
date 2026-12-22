//! Connecting agent apps, in the welcome and on the agents page: one row per app with
//! where it stands, and a first task to try once one is connected. Plain data, so it is
//! tested here. Finding apps and editing their configs is `tandem-connect`.

use std::io::ErrorKind;
use std::path::Path;

use tandem_connect::{BridgeProblem, Client, ConnectError, Status};

/// The pane's heading, and its row in the agents page's list.
pub const TITLE: &str = "Connect an agent";
/// The quiet line under the list row.
pub const LIST_NOTE: &str = "On this Mac";
/// The line under the heading.
pub const ABOUT: &str = "Pick the agent you use. It works in its own tabs, beside yours. \
     When it opens one, you see here what it does.";
/// The heading of the first task.
pub const TASK_TITLE: &str = "Try a first task";
/// The first task, to paste into the agent. It reads a public page and changes nothing.
pub const TASK: &str = "Use tandem to open Hacker News and tell me the top three stories.";
/// The button that copies the first task.
pub const COPY: &str = "Copy";
/// The same button once pressed.
pub const COPIED: &str = "Copied";

/// Where one app stands: its status, or what is wrong and what to do next.
pub type Found = (Client, Result<Status, String>);

/// One app as a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectRow {
    /// The app.
    pub client: Client,
    /// Its state in a word or two, when it needs no more.
    pub state: Option<&'static str>,
    /// The button that connects it, if pressing it can help.
    pub button: Option<&'static str>,
    /// A line under its name, and whether it reports a failure.
    pub hint: Option<(String, bool)>,
}

/// The rows: apps on this Mac first, then the rest. `ready` is false when this tandem
/// cannot be connected to from where it runs, so no row offers a button.
#[must_use]
pub fn rows(found: &[Found], ready: bool) -> Vec<ConnectRow> {
    let mut found: Vec<&Found> = found.iter().collect();
    found.sort_by_key(|(_, state)| state == &Ok(Status::NotInstalled));
    found.into_iter().map(|f| row(f, ready)).collect()
}

fn row((client, status): &Found, ready: bool) -> ConnectRow {
    let quiet = |s: &str| Some((s.to_owned(), false));
    let (state, button, hint) = match status {
        Ok(Status::NotInstalled) => (Some("Not installed"), None, None),
        Ok(Status::NotConnected) => (Some("Not connected"), Some("Connect"), None),
        Ok(Status::Connected) => (Some("Connected"), None, None),
        Ok(Status::OtherCopy) => (
            None,
            Some("Use this one"),
            quiet("Connected to another copy of tandem."),
        ),
        Ok(Status::Moved) => (
            None,
            Some("Connect again"),
            quiet("Not connected. tandem has moved since."),
        ),
        Err(why) => (None, Some("Try again"), Some((why.clone(), true))),
    };
    let button = button.filter(|_| ready);
    ConnectRow {
        client: *client,
        // The button says it.
        state: state.filter(|_| button.is_none()),
        button,
        hint,
    }
}

/// The line over the first task, or `None` while no app is connected. `last` is the app
/// the human connected just now, which has to read its config again first.
#[must_use]
pub fn task_lead(found: &[Found], last: Option<Client>) -> Option<String> {
    let connected = |c: Client| found.contains(&(c, Ok(Status::Connected)));
    if let Some(client) = last.filter(|c| connected(*c)) {
        let restart = match client {
            Client::ClaudeCode => "Start a new Claude Code session",
            Client::ClaudeDesktop => "Quit and reopen Claude Desktop",
            Client::Cursor => "Quit and reopen Cursor",
            Client::Codex => "Start a new Codex session",
        };
        return Some(format!("{restart}, then paste this in."));
    }
    let first = Client::ALL.into_iter().find(|c| connected(*c))?;
    Some(format!("Paste this into {}.", first.name()))
}

/// Why this tandem cannot be connected to from where it runs, and what to do.
#[must_use]
pub fn bridge_problem(problem: BridgeProblem) -> &'static str {
    match problem {
        BridgeProblem::Temporary => {
            "tandem is running from a temporary place, such as its disk image. Drag it to \
             Applications and open it from there. Then connect your agent."
        }
        BridgeProblem::Missing => {
            "tandem can't find its own files. If you moved it, quit and open it again. Then \
             connect your agent."
        }
    }
}

/// What went wrong with an app's config and what to do next, in plain words. Paths
/// under `home` start with `~`.
#[must_use]
pub fn problem(error: &ConnectError, home: &Path) -> String {
    let short = |path: &Path| match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    };
    match error {
        ConnectError::Bridge(problem) => bridge_problem(*problem).to_owned(),
        ConnectError::Unreadable { path, reason } => format!(
            "tandem left {} alone: {reason}. Fix the file, then try again.",
            short(path)
        ),
        ConnectError::Io { path, source, .. } => match source.kind() {
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => format!(
                "tandem isn't allowed to change {}. Check its permissions, then try again.",
                short(path)
            ),
            ErrorKind::StorageFull => {
                "Your disk is full. Free some space, then try again.".to_owned()
            }
            _ => format!("Couldn't read or write {}. Try again.", short(path)),
        },
        ConnectError::NotKept { path } => format!(
            "Another app changed {} at the same moment. Try again.",
            short(path)
        ),
    }
}

/// How connecting went, in the words telemetry sends.
#[must_use]
pub fn outcome(result: &Result<(), ConnectError>) -> &'static str {
    match result {
        Ok(()) => "connected",
        Err(ConnectError::Bridge(BridgeProblem::Temporary)) => "temporary_place",
        Err(ConnectError::Bridge(BridgeProblem::Missing)) => "app_moved",
        Err(ConnectError::Unreadable { .. }) => "config_unreadable",
        Err(ConnectError::Io { .. }) => "config_io",
        Err(ConnectError::NotKept { .. }) => "config_changed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(status: Status) -> Vec<Found> {
        Client::ALL.into_iter().map(|c| (c, Ok(status))).collect()
    }

    #[test]
    fn apps_on_this_mac_come_first() {
        let mut found = all(Status::NotConnected);
        found[0].1 = Ok(Status::NotInstalled);
        let order: Vec<Client> = rows(&found, true).iter().map(|r| r.client).collect();
        assert_eq!(
            order,
            [
                Client::ClaudeDesktop,
                Client::Cursor,
                Client::Codex,
                Client::ClaudeCode
            ]
        );
    }

    #[test]
    fn each_state_has_its_words_and_button() {
        let one = |status, ready| rows(&[(Client::Codex, Ok(status))], ready).remove(0);
        let r = one(Status::NotInstalled, true);
        assert_eq!((r.state, r.button), (Some("Not installed"), None));
        let r = one(Status::NotConnected, true);
        assert_eq!((r.state, r.button), (None, Some("Connect")));
        let r = one(Status::Connected, true);
        assert_eq!((r.state, r.button), (Some("Connected"), None));
        for status in [Status::OtherCopy, Status::Moved] {
            let r = one(status, true);
            assert!(r.button.is_some());
            assert!(r.hint.is_some_and(|(_, failed)| !failed));
        }
    }

    #[test]
    fn a_failure_says_why_and_offers_another_go() {
        let row = rows(&[(Client::Cursor, Err("Why.".into()))], true).remove(0);
        assert_eq!(row.hint, Some(("Why.".to_owned(), true)));
        assert_eq!(row.button, Some("Try again"));
    }

    #[test]
    fn no_button_shows_from_a_disk_image() {
        for status in [Status::NotConnected, Status::OtherCopy, Status::Moved] {
            assert!(rows(&all(status), false).iter().all(|r| r.button.is_none()));
        }
        assert_eq!(
            rows(&all(Status::NotConnected), false)[0].state,
            Some("Not connected")
        );
    }

    #[test]
    fn the_first_task_waits_for_a_connected_app() {
        let mut found = all(Status::NotConnected);
        assert_eq!(task_lead(&found, Some(Client::Codex)), None);
        found[3].1 = Ok(Status::Connected);
        assert_eq!(
            task_lead(&found, Some(Client::Codex)).as_deref(),
            Some("Start a new Codex session, then paste this in.")
        );
        assert_eq!(
            task_lead(&found, None).as_deref(),
            Some("Paste this into Codex.")
        );
    }

    #[test]
    fn problems_name_the_file_from_home_and_what_to_do() {
        let home = Path::new("/Users/ada");
        let path = home.join(".cursor/mcp.json");
        let text = problem(
            &ConnectError::Unreadable {
                path: path.clone(),
                reason: "it is not valid JSON".into(),
            },
            home,
        );
        assert_eq!(
            text,
            "tandem left ~/.cursor/mcp.json alone: it is not valid JSON. Fix the file, then try again."
        );
        let denied = ConnectError::Io {
            action: "writing",
            path,
            source: ErrorKind::PermissionDenied.into(),
        };
        assert!(problem(&denied, home).contains("isn't allowed to change ~/.cursor/mcp.json"));
        assert_eq!(outcome(&Err(denied)), "config_io");
        assert_eq!(outcome(&Ok(())), "connected");
    }

    #[test]
    fn copy_is_calm() {
        for s in [
            TITLE,
            LIST_NOTE,
            ABOUT,
            TASK_TITLE,
            TASK,
            bridge_problem(BridgeProblem::Temporary),
            bridge_problem(BridgeProblem::Missing),
        ] {
            assert!(!s.contains('!'), "{s}");
        }
    }
}
