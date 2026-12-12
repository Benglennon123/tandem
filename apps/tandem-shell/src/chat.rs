//! Chat in the agent panel: one Claude Code process per tab, started on the first
//! question and ended when the tab closes or tandem quits. What it says goes back to
//! the tab's window. See ADR 0081.
//!
//! Runs on the main thread. Each session's reader thread posts its events here.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use tandem_chat::{Here, Runner, Session, find_claude};
use tandem_core::TabId;
use tandem_engine_cef::embed::post_to_ui;
use tandem_ui_mac::model::chat::NO_CLAUDE;

thread_local! {
    static SESSIONS: RefCell<HashMap<TabId, Session>> = RefCell::new(HashMap::new());
}

/// The human asked the agent in `tab`'s panel. Starts its agent first if needed.
pub(crate) fn ask(tab: TabId, here: &Here, message: &str) {
    let text = here.wrap(message);
    let sent = SESSIONS.with(|s| {
        let mut sessions = s.borrow_mut();
        let session = match sessions.entry(tab) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(start(tab)?),
        };
        session.send(&text).map_err(|e| {
            tracing::warn!(%tab, error = %e, "could not send to the chat agent");
            "The agent stopped. Ask again to start it.".to_owned()
        })
    });
    if let Err(why) = sent {
        // The next question starts a fresh agent.
        SESSIONS.with(|s| s.borrow_mut().remove(&tab));
        crate::chrome::chat_failed(tab, &why);
    }
}

/// Ends `tab`'s agent, when the tab closes.
pub(crate) fn stop(tab: TabId) {
    let session = SESSIONS.with(|s| s.borrow_mut().remove(&tab));
    if let Some(session) = session {
        tracing::info!(%tab, "chat agent ended with its tab");
        session.stop();
    }
}

fn start(tab: TabId) -> Result<Session, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or(NO_CLAUDE)?;
    let program = find_claude(&home).ok_or(NO_CLAUDE)?;
    let bridge = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("tandem-mcp")))
        .filter(|p| p.exists())
        .ok_or("This copy of tandem has no tandem-mcp.")?;
    let runner = Runner {
        program,
        bridge,
        socket: Some(tandem_core::paths::default_socket_path()),
        folder: tandem_core::paths::default_profile_dir().join("chat"),
    };
    tracing::info!(%tab, program = %runner.program.display(), "starting chat agent");
    Session::start(&runner, move |event| {
        post_to_ui(move || {
            if event.is_none() {
                SESSIONS.with(|s| s.borrow_mut().remove(&tab));
            }
            crate::chrome::chat_event(tab, event);
        });
    })
    .map_err(|e| {
        tracing::warn!(%tab, error = %e, "could not start the chat agent");
        format!("Couldn't start Claude Code: {e}")
    })
}
