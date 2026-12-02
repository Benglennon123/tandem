//! Draws CEF's dialogs and permission prompts over their tabs.
//!
//! The engine decides what to ask and remembers the answers. This module only shows
//! a [`TabPrompt`] over the page's view and passes the human's answer back. Runs on
//! the main thread, which is CEF's UI thread on macOS.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use objc2::MainThreadMarker;
use tandem_core::SitePermission;
use tandem_engine_cef::prompts::{self, Prompt, PromptHost, PromptId, PromptKind, WebNotification};
use tandem_session::SitePermissions;
use tandem_ui_mac::mac::{Choice, PromptField, PromptSpec, TabPrompt};

use crate::notifications;

thread_local! {
    /// Prompts on screen, with the browser each belongs to.
    static OPEN: RefCell<HashMap<PromptId, (i32, TabPrompt)>> = RefCell::new(HashMap::new());
}

/// The profile's site permissions, opened once and shared by page prompts and the
/// broker's approvals.
pub(crate) fn store() -> Arc<SitePermissions> {
    static STORE: OnceLock<Arc<SitePermissions>> = OnceLock::new();
    Arc::clone(STORE.get_or_init(|| {
        let profile = tandem_core::paths::default_profile_dir();
        let store = SitePermissions::open(&profile).unwrap_or_else(|error| {
            tracing::warn!(%error, profile = %profile.display(), "site permissions will not persist");
            SitePermissions::new()
        });
        Arc::new(store)
    }))
}

/// Installs the host. Call on the main thread from CEF's ready hook, before any tab.
pub(crate) fn install() {
    prompts::install(Rc::new(Host), store());
}

/// Gives keyboard focus to the open prompt of a browser, if it has one.
/// Returns false when there is none, so the page can take focus instead.
pub(crate) fn focus(browser: i32) -> bool {
    OPEN.with(|open| {
        open.borrow()
            .values()
            .find(|(b, p)| *b == browser && p.is_open())
            .map(|(_, p)| p.focus())
            .is_some()
    })
}

struct Host;

impl PromptHost for Host {
    fn show(&self, prompt: Prompt) {
        let Prompt {
            id,
            browser,
            agent,
            kind,
            copy,
            view,
            reply,
        } = prompt;
        let (Some(mtm), Some(view)) = (MainThreadMarker::new(), view) else {
            // Dropping the reply declines, so the page does not hang.
            tracing::warn!(id, browser, "no view to show a prompt over");
            return;
        };
        let asks_notifications = matches!(&kind, PromptKind::Permission(p) if p.contains(&SitePermission::Notifications));
        let spec = PromptSpec {
            code: None,
            agent,
            title: copy.title,
            message: copy.message,
            fields: copy
                .fields
                .into_iter()
                .map(|f| PromptField {
                    placeholder: f.placeholder,
                    initial: f.initial,
                    secret: f.secret,
                })
                .collect(),
            accept: copy.accept,
            decline: copy.decline,
            also: None,
            modal: kind.blocks_page(),
            takes_focus: true,
        };
        let on_answer = Box::new(move |choice: Choice, fields: Vec<String>| {
            let accepted = choice.accepted();
            let closed = OPEN.with(|open| open.borrow_mut().remove(&id));
            drop(closed);
            if accepted && asks_notifications {
                notifications::request_authorization();
            }
            reply.answer(accepted, &fields);
        });
        let shown = TabPrompt::show(mtm, &view, &spec, on_answer);
        OPEN.with(|open| open.borrow_mut().insert(id, (browser, shown)));
    }

    fn dismiss(&self, id: PromptId) {
        let closed = OPEN.with(|open| open.borrow_mut().remove(&id));
        if let Some((_, prompt)) = closed {
            prompt.dismiss();
        }
    }

    fn notify(&self, notification: WebNotification) {
        notifications::post(&notification);
    }
}
