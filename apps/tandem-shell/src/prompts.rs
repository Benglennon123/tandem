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
use tandem_access::Access;
use tandem_core::SitePermission;
use tandem_engine_cef::prompts::{
    self, First, Prompt, PromptHost, PromptId, PromptKind, WebNotification,
};
use tandem_session::SitePermissions;
use tandem_ui_mac::mac::{Choice, ChooserSpec, PromptField, PromptRow, PromptSpec, TabPrompt};
use tandem_ui_mac::model::access_off::tells;

use crate::{access_first, access_off, chrome, notifications, passkeys};

thread_local! {
    /// Prompts on screen, with the browser each belongs to.
    static OPEN: RefCell<HashMap<PromptId, (i32, TabPrompt)>> = RefCell::new(HashMap::new());
}

/// Removes every prompt still on screen, declining each. Call before `CefShutdown`:
/// a prompt left in `OPEN` would otherwise drop with the thread's locals at exit and
/// answer CEF after it has shut down.
pub(crate) fn close_all() {
    let open: Vec<_> = OPEN.with(|open| open.borrow_mut().drain().collect());
    for (_, (_, prompt)) in open {
        prompt.dismiss();
    }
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
        if let Some(outcome) = store.outcome() {
            crate::reliability::report("permissions", outcome);
        }
        Arc::new(store)
    }))
}

/// Installs the host. Call on the main thread from CEF's ready hook, before any tab.
pub(crate) fn install() {
    prompts::install(Rc::new(Host), store());
    access_first::warm();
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

/// The macOS access each site permission needs on this Mac, in the order to ask.
fn system_access(permissions: &[SitePermission]) -> Vec<Access> {
    permissions
        .iter()
        .filter_map(|p| access_first::access_of(*p))
        .collect()
}

/// Asks macOS for each access in turn, then calls `done` on the main thread with the
/// ones to tell the human are off. macOS shows its prompt only for one it has not
/// asked about, so the rest answer at once.
fn ask_then(mut left: Vec<Access>, mut off: Vec<Access>, done: impl FnOnce(Vec<Access>) + 'static) {
    if left.is_empty() {
        done(off);
        return;
    }
    let next = left.remove(0);
    tandem_access::check(next, move |before| {
        tandem_access::ask(next, move |after| {
            tracing::info!(access = ?next, ?before, ?after, "macOS access before a site permission");
            if tells(next, before, after) {
                off.push(next);
            }
            ask_then(left, off, done);
        });
    });
}

/// Says over the page of `browser` that `off` is kept from tandem. Only a page the
/// human drives says so: an agent cannot open System Settings.
fn tell_off(browser: i32, off: &[Access]) {
    let Some(tab) = passkeys::tab_of(browser).filter(|_| !off.is_empty()) else {
        return;
    };
    if chrome::with_tab(tab, |chrome| chrome::human_drives(chrome, tab)) == Some(true) {
        access_off::tell(tab, off);
    }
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
        let modal = kind.blocks_page();
        let takes_focus = kind.takes_focus();
        // A sign-in with accounts is a chooser. Its notices are plain cards.
        let chooser = match kind {
            PromptKind::SignIn {
                icon, rows, note, ..
            } if !rows.is_empty() => Some(ChooserSpec {
                icon,
                title: copy.title.clone(),
                subtitle: copy.message.clone(),
                rows: rows
                    .into_iter()
                    .map(|row| PromptRow {
                        name: row.name,
                        detail: row.detail,
                        picture: row.picture,
                        more: row.more,
                    })
                    .collect(),
                primary: (!copy.accept.is_empty()).then(|| copy.accept.clone()),
                note,
                modal,
                takes_focus,
            }),
            _ => None,
        };
        let spec = PromptSpec {
            site: None,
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
            modal,
            takes_focus,
        };
        let on_answer = Box::new(move |choice: Choice, fields: Vec<String>| {
            let accepted = choice.accepted();
            let closed = OPEN.with(|open| open.borrow_mut().remove(&id));
            drop(closed);
            if let Choice::Row(index) = choice {
                reply.pick(index);
                return;
            }
            if accepted && asks_notifications {
                notifications::request_authorization();
            }
            reply.answer(accepted, &fields);
        });
        let shown = match &chooser {
            Some(chooser) => TabPrompt::show_chooser(mtm, &view, chooser, on_answer),
            None => TabPrompt::show(mtm, &view, &spec, on_answer),
        };
        OPEN.with(|open| open.borrow_mut().insert(id, (browser, shown)));
        crate::chrome::reveal_prompt(browser);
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

    fn first(&self, browser: i32, same_origin: bool, asked: &[SitePermission]) -> First {
        access_first::who(browser, same_origin, asked)
    }

    fn ask_system(&self, asked: &[SitePermission], done: Box<dyn FnOnce(Vec<SitePermission>)>) {
        access_first::ask(asked.to_vec(), Vec::new(), done);
    }

    fn before_grant(&self, browser: i32, permissions: &[SitePermission], done: Box<dyn FnOnce()>) {
        // macOS is asked first, as Chrome does, so its dialog comes before the page
        // starts the camera, and a site never holds a grant macOS has not been asked
        // about.
        ask_then(system_access(permissions), Vec::new(), move |off| {
            done();
            tell_off(browser, &off);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_asked_of_macos_and_the_rest_are_not() {
        let asked = system_access(&[
            SitePermission::Notifications,
            SitePermission::Camera,
            SitePermission::Microphone,
            SitePermission::Location,
            SitePermission::LocalNetwork,
            SitePermission::Clipboard,
        ]);
        assert_eq!(
            asked,
            vec![Access::Camera, Access::Microphone, Access::Location]
        );
    }
}
