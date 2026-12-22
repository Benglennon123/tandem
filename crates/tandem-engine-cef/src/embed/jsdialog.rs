//! JavaScript dialogs: an agent's tab keeps them for the agent, the human's tabs show
//! them as prompts. So does an agent's tab while the human has it.
//!
//! In a tab an agent drives, `alert`, `confirm`, `prompt` and `beforeunload` never
//! show and never pause the agent. Chromium's callback waits in [`AGENT`] until the
//! agent answers through `handle_dialog`. In the human's tabs the dialog goes to
//! `prompts`, as before. Everything here runs on the CEF UI thread.

use std::cell::RefCell;

use tandem_core::{DialogAnswer, OpenDialog};

use super::*;
use crate::agent::dialogs::{AgentDialogs, from_site};
use crate::site::Dialog;

thread_local! {
    /// The open dialog of each agent browser, with Chromium's callback.
    static AGENT: RefCell<AgentDialogs<JsdialogCallback>> = RefCell::new(AgentDialogs::default());
}

/// The dialog handler for one page.
pub(super) fn handler(owner: OwnerSlot) -> JsdialogHandler {
    TabDialogs::new(owner.clone(), crate::prompts::dialog_handler(owner))
}

/// The dialog open in an agent's browser, if any.
pub(crate) fn current(browser: i32) -> Option<OpenDialog> {
    AGENT.with(|a| a.borrow().current(browser).cloned())
}

/// Answers the dialog open in an agent's browser. One-line error when it does not fit.
pub(crate) fn answer(browser: i32, answer: DialogAnswer) -> Result<(), String> {
    let reply = AGENT.with(|a| a.borrow_mut().answer(browser, answer))?;
    let text = CefString::from(reply.text.as_str());
    reply.callback.cont(i32::from(reply.accept), Some(&text));
    tracing::info!(browser, accept = reply.accept, "agent answered a dialog");
    Ok(())
}

/// The page is closing, so nothing can answer its dialog now. Declines it, as the page
/// waits on it and could not unload.
pub(super) fn page_closing(browser: i32) {
    if let Some(callback) = AGENT.with(|a| a.borrow_mut().reset(browser)) {
        callback.cont(0, None);
    }
}

/// Whether a dialog is kept for the agent: an agent drives the page, and not the human
/// who took it or was asked for. A closing page's never is, as nothing would answer it.
fn is_agent(owner: &OwnerSlot, browser: Option<&Browser>) -> bool {
    !browser.is_some_and(host_view::is_closing)
        && crate::prompts::owner_of(owner).is_some_and(|o| !o.hold.human_drives())
}

/// Keeps a dialog for the agent. Any dialog it replaced is declined.
fn keep(browser: &Browser, dialog: &Dialog, callback: &JsdialogCallback) {
    let open = from_site(dialog);
    tracing::info!(
        browser = browser.identifier(),
        kind = open.kind.name(),
        "agent dialog open"
    );
    let old = AGENT.with(|a| {
        a.borrow_mut()
            .open(browser.identifier(), open, callback.clone())
    });
    if let Some(old) = old {
        old.cont(0, None);
    }
}

wrap_jsdialog_handler! {
    struct TabDialogs {
        owner: OwnerSlot,
        human: JsdialogHandler,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            suppress_message: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if browser.as_deref().is_some_and(|b| crate::ahead::refuse(b.identifier(), Holdback::Dialog)) {
                if let Some(suppress) = suppress_message {
                    *suppress = 1;
                }
                return 0;
            }
            let (true, Some(page), Some(reply)) = (is_agent(&self.owner, browser.as_deref()), browser.as_deref(), callback.as_deref()) else {
                return self.human.on_jsdialog(
                    browser,
                    origin_url,
                    dialog_type,
                    message_text,
                    default_prompt_text,
                    callback,
                    suppress_message,
                );
            };
            let message = message_text.map(CefString::to_string).unwrap_or_default();
            let dialog = match dialog_type {
                JsdialogType::CONFIRM => Dialog::Confirm { message },
                JsdialogType::PROMPT => Dialog::Prompt {
                    message,
                    default_text: default_prompt_text.map(CefString::to_string).unwrap_or_default(),
                },
                _ => Dialog::Alert { message },
            };
            keep(page, &dialog, reply);
            1
        }

        fn on_before_unload_dialog(
            &self,
            browser: Option<&mut Browser>,
            message_text: Option<&CefString>,
            is_reload: ::std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> ::std::os::raw::c_int {
            if let (Some(b), Some(reply)) = (browser.as_deref(), callback.as_deref())
                && crate::ahead::refuse(b.identifier(), Holdback::Dialog)
            {
                reply.cont(1, None);
                return 1;
            }
            let (true, Some(page), Some(reply)) = (is_agent(&self.owner, browser.as_deref()), browser.as_deref(), callback.as_deref()) else {
                return self.human.on_before_unload_dialog(browser, message_text, is_reload, callback);
            };
            keep(page, &Dialog::BeforeUnload { is_reload: is_reload != 0 }, reply);
            1
        }

        fn on_reset_dialog_state(&self, browser: Option<&mut Browser>) {
            if let Some(page) = browser.as_deref() {
                // Chromium dropped the dialog itself, as on navigation. Never call it.
                drop(AGENT.with(|a| a.borrow_mut().reset(page.identifier())));
            }
            self.human.on_reset_dialog_state(browser);
        }

        fn on_dialog_closed(&self, browser: Option<&mut Browser>) {
            self.human.on_dialog_closed(browser);
        }
    }
}
