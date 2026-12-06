//! Hands the account commands to the app, which owns the account. See ADR 0063.

use std::sync::OnceLock;

use crate::model::Command;

/// What the app does with [`Command::SignIn`], [`Command::SignOut`] and
/// [`Command::ShowAccount`].
type Handler = Box<dyn Fn(Command) + Send + Sync>;

static HANDLER: OnceLock<Handler> = OnceLock::new();

/// Sets what the account commands do. Call once at launch, when the account is on.
pub fn set_account_handler(handler: impl Fn(Command) + Send + Sync + 'static) {
    if HANDLER.set(Box::new(handler)).is_err() {
        tracing::warn!("account handler set twice; keeping the first");
    }
}

/// Runs an account command, if the app took them.
pub(crate) fn run(command: Command) {
    match HANDLER.get() {
        Some(handler) => handler(command),
        None => tracing::warn!(command = command.name(), "no account handler"),
    }
}
