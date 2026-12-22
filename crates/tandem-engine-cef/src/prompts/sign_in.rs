//! Prompts FedCM raises: choose an account to sign in to a site with.

use cef::*;

use super::{Callback, Chosen, NewPrompt, PromptId, PromptKind, host_for, present, withdraw};
use crate::site::Copy;

/// Asks the human to sign in with one of `kind`'s rows. Returns the prompt, or `None`
/// if nothing can ask, in which case `on_choice` is dropped without a call.
pub(crate) fn ask_sign_in(
    browser: &Browser,
    kind: PromptKind,
    copy: Copy,
    on_choice: Box<dyn FnOnce(Option<Chosen>)>,
) -> Option<PromptId> {
    let installed = host_for(browser)?;
    Some(present(
        &installed,
        NewPrompt {
            browser: browser.clone(),
            kind,
            copy,
            note: None,
            callback: Callback::Choose(on_choice),
            cef_prompt: None,
            // FedCM runs only in the human's tabs.
            owner: None,
        },
    ))
}

/// Takes back prompt `id`, which the page no longer waits on. Its callback is dropped
/// without a call.
pub(crate) fn withdraw_one(id: PromptId) {
    withdraw(vec![id]);
}
