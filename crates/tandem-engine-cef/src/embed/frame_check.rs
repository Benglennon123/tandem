//! Browser side of [`crate::frame_check`]: asks a page's main frame, before a
//! capture, whether it is at its top and holds a secret field in use, and hands
//! the answer to the capture waiting for it. It also keeps each page's last
//! answer to whether it holds unsent input, see [`holds_input`].

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use tokio::sync::oneshot;

use super::*;
use crate::frame_check::{ANSWER_MESSAGE, ASK_MESSAGE};
use crate::frame_guard::{Check, parse_check};

/// Captures waiting for their page's answer, by browser ID.
type Waiting = HashMap<i32, Vec<oneshot::Sender<Option<Check>>>>;

static WAITING: LazyLock<Mutex<Waiting>> = LazyLock::new(Mutex::default);

fn waiting() -> MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Each page's last answer to whether it holds unsent input, by browser ID.
static EDITED: LazyLock<Mutex<HashMap<i32, bool>>> = LazyLock::new(Mutex::default);

fn edited() -> MutexGuard<'static, HashMap<i32, bool>> {
    EDITED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the page held unsent input when it last answered, since the last
/// [`unasked`]. `None` when it has not answered.
pub(super) fn holds_input(browser: i32) -> Option<bool> {
    edited().get(&browser).copied()
}

/// Forgets the page's last answer: it is about to be asked again, or may not be.
pub(super) fn unasked(browser: i32) {
    edited().remove(&browser);
}

/// Asks the page's main frame and waits for its answer. `None` when the page
/// could not answer, which refuses the capture. Callers bound the wait.
pub(super) async fn ask(handle: &BrowserHandle) -> Option<Check> {
    let (tx, rx) = oneshot::channel();
    let sent = handle
        .call(move |live| {
            let frame = live.browser.main_frame()?;
            let mut ask = process_message_create(Some(&CefString::from(ASK_MESSAGE)))?;
            waiting().entry(live.id()).or_default().push(tx);
            frame.send_process_message(ProcessId::RENDERER, Some(&mut ask));
            Some(())
        })
        .await;
    sent.ok().flatten()?;
    rx.await.ok().flatten()
}

/// Forgets a closed browser's waiting captures, which then fail.
pub(super) fn forget(browser: i32) {
    waiting().remove(&browser);
    unasked(browser);
}

/// Hands a renderer's answer to the captures waiting on it. Returns true if the
/// message was one.
pub(super) fn on_process_message(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != ANSWER_MESSAGE {
        return false;
    }
    let (Some(browser), Some(frame)) = (browser, frame) else {
        return true;
    };
    if frame.is_main() == 0 {
        return true;
    }
    let check = message
        .argument_list()
        .map(|args| CefString::from(&args.string(0)).to_string())
        .and_then(|text| parse_check(&text));
    if let Some(check) = check {
        edited().insert(browser.identifier(), check.edited || check.secret);
    }
    let waiters = waiting().remove(&browser.identifier()).unwrap_or_default();
    for tx in waiters {
        let _ = tx.send(check);
    }
    true
}
