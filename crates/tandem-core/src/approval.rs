//! What an agent must wait for the human to approve, and the human's answer.
//!
//! Some actions cannot be taken back, such as sending a message, paying or deleting.
//! The broker holds them, and the tab waits in
//! [`crate::Control::AwaitingApproval`] until the human answers. Page JavaScript asks
//! once per site the same way. See ADR 0037.

use serde::{Deserialize, Serialize};

/// What the agent is waiting on the human to approve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Ask {
    /// Which kind of approval.
    pub kind: AskKind,
    /// The action in a few words, such as `click "Send"`.
    pub what: String,
    /// The site, such as `mail.google.com`.
    pub site: String,
    /// It spends money, so it is only ever allowed once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub payment: bool,
}

/// Which kind of approval an [`Ask`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    /// An action that cannot be undone. Allowed, it runs at once.
    Commit,
    /// Running the agent's JavaScript in the page. Allowed, the agent runs it again.
    Script,
}

/// The human's answer to an [`Ask`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// Allow this one time.
    Once,
    /// Allow on this site until the agent disconnects. Never for a payment.
    Site,
    /// Allow on this site from now on, kept in the profile. Scripts only.
    Always,
    /// Do not allow it. A script stays refused on the site until the human clears it.
    Deny,
}

impl Ask {
    /// The answers the human may give, in the order shown, the first being the
    /// default. A payment is only ever allowed once.
    #[must_use]
    pub fn answers(&self) -> &'static [Answer] {
        match (self.kind, self.payment) {
            (AskKind::Commit, true) => &[Answer::Once, Answer::Deny],
            (AskKind::Commit, false) => &[Answer::Once, Answer::Site, Answer::Deny],
            (AskKind::Script, _) => &[Answer::Once, Answer::Always, Answer::Deny],
        }
    }

    /// The one line the chrome shows while the tab waits, such as
    /// `Approve: click "Send"`.
    #[must_use]
    pub fn status(&self) -> String {
        match self.kind {
            AskKind::Commit => format!("Approve: {}", self.what),
            AskKind::Script => format!("Approve scripts on {}", self.site),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(kind: AskKind, payment: bool) -> Ask {
        Ask {
            kind,
            what: "click \"Send\"".into(),
            site: "mail.example".into(),
            payment,
        }
    }

    #[test]
    fn a_payment_is_only_ever_allowed_once() {
        assert_eq!(
            ask(AskKind::Commit, true).answers(),
            [Answer::Once, Answer::Deny]
        );
        assert!(
            ask(AskKind::Commit, false)
                .answers()
                .contains(&Answer::Site)
        );
        assert!(
            !ask(AskKind::Commit, false)
                .answers()
                .contains(&Answer::Always)
        );
        assert!(
            ask(AskKind::Script, false)
                .answers()
                .contains(&Answer::Always)
        );
    }

    #[test]
    fn serializes_for_agents() {
        let json = serde_json::to_value(ask(AskKind::Commit, false)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "kind": "commit",
                "what": "click \"Send\"",
                "site": "mail.example",
            })
        );
    }
}
