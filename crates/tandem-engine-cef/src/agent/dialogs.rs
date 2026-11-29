//! Dialogs in agent tabs, as plain data: which one is open and how an answer applies.
//!
//! Chromium opens at most one JavaScript dialog per browser at a time and waits for its
//! callback. For an agent tab the dialog handler keeps that callback here instead of
//! showing a prompt, so the page waits but the agent does not: results and snapshots
//! report the dialog, and `handle_dialog` answers it. Generic over the callback, so the
//! rules are tested without CEF.

use std::collections::HashMap;

use tandem_core::{DialogAnswer, DialogKind, OpenDialog};

use crate::site::Dialog;

/// The open dialog of each agent browser, keyed by CEF browser ID.
#[derive(Debug)]
pub(crate) struct AgentDialogs<C> {
    open: HashMap<i32, (OpenDialog, C)>,
}

impl<C> Default for AgentDialogs<C> {
    fn default() -> Self {
        Self {
            open: HashMap::new(),
        }
    }
}

/// What to send back through the dialog's callback.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reply<C> {
    /// The callback to finish.
    pub callback: C,
    /// OK or leave, versus cancel or stay.
    pub accept: bool,
    /// The prompt's text. Empty for other dialogs.
    pub text: String,
}

impl<C> AgentDialogs<C> {
    /// A dialog opened. Returns the callback of one it replaced, to decline.
    pub(crate) fn open(&mut self, browser: i32, dialog: OpenDialog, callback: C) -> Option<C> {
        self.open
            .insert(browser, (dialog, callback))
            .map(|(_, old)| old)
    }

    /// The dialog open in this browser, if any.
    pub(crate) fn current(&self, browser: i32) -> Option<&OpenDialog> {
        self.open.get(&browser).map(|(dialog, _)| dialog)
    }

    /// Applies the agent's answer. One-line error when it does not fit.
    pub(crate) fn answer(
        &mut self,
        browser: i32,
        answer: DialogAnswer,
    ) -> Result<Reply<C>, String> {
        let Some((dialog, _)) = self.open.get(&browser) else {
            return Err("no dialog is open in this tab".to_owned());
        };
        if answer.text.is_some() && dialog.kind != DialogKind::Prompt {
            return Err(format!(
                "text only applies to a prompt, and this is a {}",
                dialog.kind.name()
            ));
        }
        // An alert has only OK.
        let accept = answer.accept || dialog.kind == DialogKind::Alert;
        let text = match (answer.text, accept) {
            (Some(text), true) => text,
            (None, true) => dialog.default_text.clone().unwrap_or_default(),
            (_, false) => String::new(),
        };
        let (_, callback) = self.open.remove(&browser).ok_or_else(String::new)?;
        Ok(Reply {
            callback,
            accept,
            text,
        })
    }

    /// Chromium took the dialog back, as on navigation. Returns its callback to drop
    /// without calling.
    pub(crate) fn reset(&mut self, browser: i32) -> Option<C> {
        self.open.remove(&browser).map(|(_, callback)| callback)
    }
}

/// The agent's view of a dialog Chromium reported.
pub(crate) fn from_site(dialog: &Dialog) -> OpenDialog {
    let (kind, message, default_text) = match dialog {
        Dialog::Alert { message } => (DialogKind::Alert, message.clone(), None),
        Dialog::Confirm { message } => (DialogKind::Confirm, message.clone(), None),
        Dialog::Prompt {
            message,
            default_text,
        } => (
            DialogKind::Prompt,
            message.clone(),
            Some(default_text.clone()),
        ),
        Dialog::BeforeUnload { .. } => (DialogKind::BeforeUnload, String::new(), None),
    };
    OpenDialog {
        kind,
        message,
        default_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(accept: bool, text: Option<&str>) -> DialogAnswer {
        DialogAnswer {
            accept,
            text: text.map(str::to_owned),
        }
    }

    fn prompt() -> OpenDialog {
        from_site(&Dialog::Prompt {
            message: "Type the name.".to_owned(),
            default_text: "Vega".to_owned(),
        })
    }

    #[test]
    fn an_open_dialog_is_reported_until_answered() {
        let mut dialogs = AgentDialogs::default();
        assert!(dialogs.current(1).is_none());
        assert!(dialogs.open(1, prompt(), "cb").is_none());
        assert_eq!(dialogs.current(1).map(|d| d.kind), Some(DialogKind::Prompt));
        assert!(dialogs.current(2).is_none());
        let reply = dialogs.answer(1, answer(true, Some("Orion"))).unwrap();
        assert_eq!(
            reply,
            Reply {
                callback: "cb",
                accept: true,
                text: "Orion".to_owned()
            }
        );
        assert!(dialogs.current(1).is_none());
        assert_eq!(
            dialogs.answer(1, answer(true, None)).unwrap_err(),
            "no dialog is open in this tab"
        );
    }

    #[test]
    fn a_prompt_accepted_without_text_keeps_its_default() {
        let mut dialogs = AgentDialogs::default();
        dialogs.open(1, prompt(), ());
        assert_eq!(dialogs.answer(1, answer(true, None)).unwrap().text, "Vega");
        dialogs.open(1, prompt(), ());
        let cancelled = dialogs.answer(1, answer(false, Some("x"))).unwrap();
        assert!(!cancelled.accept);
        assert_eq!(cancelled.text, "");
    }

    #[test]
    fn text_is_refused_for_other_dialogs_and_keeps_them_open() {
        let mut dialogs = AgentDialogs::default();
        let confirm = from_site(&Dialog::Confirm {
            message: "Sure?".to_owned(),
        });
        dialogs.open(1, confirm, ());
        assert_eq!(
            dialogs.answer(1, answer(true, Some("yes"))).unwrap_err(),
            "text only applies to a prompt, and this is a confirm"
        );
        assert!(dialogs.current(1).is_some());
        assert!(!dialogs.answer(1, answer(false, None)).unwrap().accept);
    }

    #[test]
    fn an_alert_always_closes_with_ok() {
        let mut dialogs = AgentDialogs::default();
        let alert = from_site(&Dialog::Alert {
            message: "Saved".to_owned(),
        });
        dialogs.open(1, alert, ());
        assert!(dialogs.answer(1, answer(false, None)).unwrap().accept);
    }

    #[test]
    fn a_reset_or_a_second_dialog_hands_back_the_old_callback() {
        let mut dialogs = AgentDialogs::default();
        dialogs.open(1, prompt(), "first");
        assert_eq!(dialogs.open(1, prompt(), "second"), Some("first"));
        assert_eq!(dialogs.reset(1), Some("second"));
        assert_eq!(dialogs.reset(1), None);
    }

    #[test]
    fn beforeunload_has_no_message() {
        let leave = from_site(&Dialog::BeforeUnload { is_reload: false });
        assert_eq!(leave.kind, DialogKind::BeforeUnload);
        assert!(leave.message.is_empty());
    }
}
