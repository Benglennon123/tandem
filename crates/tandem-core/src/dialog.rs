//! JavaScript dialogs an agent's page opened, and the agent's answer.
//!
//! In an agent tab, `alert`, `confirm`, `prompt` and `beforeunload` never show to the
//! human and never block the agent. The dialog stays open until the agent answers it
//! with `handle_dialog`, and each result and snapshot says it is there.

use serde::{Deserialize, Serialize};

/// The longest message shown in a snapshot line, in characters.
pub const MESSAGE_CHARS: usize = 300;

/// Which kind of dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DialogKind {
    /// `alert()`: only an OK button.
    Alert,
    /// `confirm()`: OK or Cancel.
    Confirm,
    /// `prompt()`: a text field, then OK or Cancel.
    Prompt,
    /// `beforeunload`: leave the page or stay.
    BeforeUnload,
}

impl DialogKind {
    /// The name agents see, as in `confirm`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Alert => "alert",
            Self::Confirm => "confirm",
            Self::Prompt => "prompt",
            Self::BeforeUnload => "beforeunload",
        }
    }
}

/// A dialog open in a tab, waiting for the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct OpenDialog {
    /// Which kind.
    pub kind: DialogKind,
    /// The page's message. Empty for `beforeunload`, whose text Chromium does not show.
    pub message: String,
    /// What a prompt's field starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_text: Option<String>,
}

impl OpenDialog {
    /// The snapshot line, such as `- dialog confirm "Delete Vega?"`.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = format!("- dialog {}", self.kind.name());
        if !self.message.is_empty() {
            line.push_str(&format!(" {:?}", clip(&self.message)));
        }
        if let Some(text) = self.default_text.as_deref().filter(|t| !t.is_empty()) {
            line.push_str(&format!(" default={:?}", clip(text)));
        }
        line.push_str(" [answer with handleDialog]");
        line
    }

    /// The error for any other action while this dialog is open.
    #[must_use]
    pub fn blocks(&self) -> String {
        format!(
            "the page has an open {} dialog. Answer it with tandem.handleDialog first",
            self.kind.name()
        )
    }
}

/// How the agent answers a dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DialogAnswer {
    /// OK, or leave the page, when true. Cancel, or stay, when false.
    pub accept: bool,
    /// The text to enter in a prompt. Only for a prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

fn clip(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match one_line.char_indices().nth(MESSAGE_CHARS) {
        Some((end, _)) => format!("{}…", &one_line[..end]),
        None => one_line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(kind: DialogKind, message: &str, default_text: Option<&str>) -> OpenDialog {
        OpenDialog {
            kind,
            message: message.to_owned(),
            default_text: default_text.map(str::to_owned),
        }
    }

    #[test]
    fn a_line_names_the_kind_and_message() {
        let confirm = dialog(
            DialogKind::Confirm,
            "Delete Vega?\nThis cannot be undone.",
            None,
        );
        assert_eq!(
            confirm.line(),
            "- dialog confirm \"Delete Vega? This cannot be undone.\" [answer with handleDialog]"
        );
        let prompt = dialog(DialogKind::Prompt, "Name?", Some("Ada"));
        assert!(prompt.line().contains("prompt \"Name?\" default=\"Ada\""));
        let leave = dialog(DialogKind::BeforeUnload, "", None);
        assert_eq!(
            leave.line(),
            "- dialog beforeunload [answer with handleDialog]"
        );
    }

    #[test]
    fn long_messages_are_clipped() {
        let long = dialog(DialogKind::Alert, &"x".repeat(1000), None);
        assert!(long.line().chars().count() < MESSAGE_CHARS + 60);
        assert!(long.line().contains('…'));
    }

    #[test]
    fn the_blocking_error_is_one_line() {
        let alert = dialog(DialogKind::Alert, "Hi", None);
        assert_eq!(
            alert.blocks(),
            "the page has an open alert dialog. Answer it with tandem.handleDialog first"
        );
    }

    #[test]
    fn answers_round_trip_without_empty_text() {
        let answer = DialogAnswer {
            accept: true,
            text: None,
        };
        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(json, r#"{"accept":true}"#);
        assert_eq!(serde_json::from_str::<DialogAnswer>(&json).unwrap(), answer);
    }
}
