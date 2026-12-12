//! Connect an agent, on the agents page: the agent apps on this Mac, which have
//! tandem, and the button that adds or removes it. Optional, since tandem works on
//! its own. Plain data, so it is tested here. Finding apps and editing their
//! configs is `tandem-connect`.

use tandem_connect::Client;

/// The pane's heading, and its row in the agents page's list.
pub const TITLE: &str = "Connect an agent";
/// The quiet line under the list row.
pub const LIST_NOTE: &str = "Optional";
/// The line under the heading.
pub const ABOUT: &str = "Optional. tandem works on its own. Connect an agent app when \
     you want one to work in tabs beside you.";
/// The note for people who chat in a web page.
pub const WEB: &str = "Chatting on claude.ai or chatgpt.com? Web chats run on their \
     servers and can't reach your Mac. Use the Claude app or Codex instead, with the \
     same account.";
/// The tag on the app we suggest.
pub const RECOMMENDED: &str = "Recommended";
/// The button that adds tandem to an app.
pub const CONNECT: &str = "Connect";
/// The button that removes tandem from an app.
pub const DISCONNECT: &str = "Disconnect";

/// The app we suggest first.
pub const RECOMMENDED_CLIENT: Client = Client::T3Code;

/// What was found for one app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// The app.
    pub client: Client,
    /// It is on this Mac.
    pub installed: bool,
    /// Its config already has tandem.
    pub connected: bool,
}

/// What the human last did to an app this session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// tandem was added. The app needs a restart to see it.
    Connected(Client),
    /// tandem was removed.
    Disconnected(Client),
    /// Changing the app's settings failed, with why.
    Failed(Client, String),
}

/// One app as a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectRow {
    /// The app.
    pub client: Client,
    /// Its name.
    pub title: &'static str,
    /// What it is, in a line.
    pub about: &'static str,
    /// It is the one we suggest.
    pub recommended: bool,
    /// Its state in a word or two, such as "Connected".
    pub state: &'static str,
    /// The button, if any.
    pub button: Option<&'static str>,
    /// A line under the row after the human pressed its button, and whether it
    /// reports a failure.
    pub note: Option<(String, bool)>,
}

/// What each app is, in a line.
#[must_use]
pub fn about(client: Client) -> &'static str {
    match client {
        Client::T3Code => "Runs Claude Code and Codex in one app. Connects both.",
        Client::ClaudeCode => "Claude in your terminal.",
        Client::ClaudeDesktop => "The Claude desktop app, on your claude.ai account.",
        Client::Codex => "OpenAI's agent, on your ChatGPT account.",
        Client::Cursor => "The Cursor editor.",
    }
}

/// The rows, in order: the recommended app first, then apps on this Mac, then the
/// rest. `done` is what the human last pressed.
#[must_use]
pub fn rows(found: &[Found], done: Option<&Done>) -> Vec<ConnectRow> {
    let mut found = found.to_vec();
    found.sort_by_key(|f| (f.client != RECOMMENDED_CLIENT, !f.installed));
    found.into_iter().map(|f| row(f, done)).collect()
}

fn row(f: Found, done: Option<&Done>) -> ConnectRow {
    let (state, button) = match (f.connected, f.installed) {
        (true, _) => ("Connected", Some(DISCONNECT)),
        (false, true) => ("", Some(CONNECT)),
        (false, false) => ("Not on this Mac", None),
    };
    let note = match done {
        Some(Done::Connected(c)) if *c == f.client => {
            Some((format!("Restart {} to finish.", f.client.name()), false))
        }
        Some(Done::Disconnected(c)) if *c == f.client => Some((
            format!("Removed. Restart {} to finish.", f.client.name()),
            false,
        )),
        Some(Done::Failed(c, why)) if *c == f.client => Some((
            format!("Couldn't change {}'s settings. {why}", f.client.name()),
            true,
        )),
        _ => None,
    };
    ConnectRow {
        client: f.client,
        title: f.client.name(),
        about: about(f.client),
        recommended: f.client == RECOMMENDED_CLIENT,
        state,
        button,
        note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(client: Client, installed: bool, connected: bool) -> Found {
        Found {
            client,
            installed,
            connected,
        }
    }

    #[test]
    fn t3_code_leads_then_installed_apps() {
        let rows = rows(
            &[
                found(Client::ClaudeCode, false, false),
                found(Client::Cursor, true, false),
                found(Client::T3Code, false, false),
                found(Client::Codex, true, true),
            ],
            None,
        );
        let order: Vec<Client> = rows.iter().map(|r| r.client).collect();
        assert_eq!(
            order,
            [
                Client::T3Code,
                Client::Cursor,
                Client::Codex,
                Client::ClaudeCode
            ]
        );
        assert!(rows[0].recommended);
        assert!(rows[1..].iter().all(|r| !r.recommended));
    }

    #[test]
    fn buttons_follow_the_state() {
        let rows = rows(
            &[
                found(Client::T3Code, true, true),
                found(Client::Cursor, true, false),
                found(Client::Codex, false, false),
            ],
            None,
        );
        assert_eq!(
            (rows[0].state, rows[0].button),
            ("Connected", Some(DISCONNECT))
        );
        assert_eq!((rows[1].state, rows[1].button), ("", Some(CONNECT)));
        assert_eq!((rows[2].state, rows[2].button), ("Not on this Mac", None));
    }

    #[test]
    fn a_connected_but_missing_app_can_still_be_disconnected() {
        let rows = rows(&[found(Client::Cursor, false, true)], None);
        assert_eq!(rows[0].button, Some(DISCONNECT));
    }

    #[test]
    fn the_note_goes_under_the_app_pressed() {
        let all = [
            found(Client::T3Code, true, true),
            found(Client::Cursor, true, false),
        ];
        let rows = rows(&all, Some(&Done::Connected(Client::T3Code)));
        assert_eq!(
            rows[0].note,
            Some(("Restart T3 Code to finish.".to_owned(), false))
        );
        assert_eq!(rows[1].note, None);
        let failed = Done::Failed(Client::Cursor, "Bad file.".into());
        let rows = super::rows(&all, Some(&failed));
        assert_eq!(
            rows[1].note,
            Some((
                "Couldn't change Cursor's settings. Bad file.".to_owned(),
                true
            ))
        );
    }

    #[test]
    fn copy_is_calm() {
        for s in [ABOUT, WEB, TITLE, LIST_NOTE] {
            assert!(!s.contains('!'), "{s}");
        }
        for c in Client::ALL {
            assert!(!about(c).contains('!'));
        }
    }
}
