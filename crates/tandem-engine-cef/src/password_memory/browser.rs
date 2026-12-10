//! The password field memory, browser side: asks every frame of a page to empty the
//! fields that were password fields, and counts the answers.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use cef::*;
use tandem_engine::EngineError;
use tokio::sync::mpsc;

use super::{CLEAR_MESSAGE, CLEARED_MESSAGE};
use crate::embed::{BrowserHandle, devtools};

/// How long the frames may take to answer.
const TIMEOUT: Duration = Duration::from_secs(2);

/// One frame's answer: whether it is the main frame, and how many fields it emptied.
type Answer = (bool, i32);

/// Asks waiting for frames, by number.
static WAITING: LazyLock<Mutex<HashMap<i32, mpsc::UnboundedSender<Answer>>>> =
    LazyLock::new(Mutex::default);

fn waiting() -> MutexGuard<'static, HashMap<i32, mpsc::UnboundedSender<Answer>>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Empties the revealed password fields of every frame, and returns how many there
/// were. A frame other than the main one that does not answer is skipped, as when the
/// page's password fields are cleared.
pub(crate) async fn clear(browser: &BrowserHandle) -> Result<u64, EngineError> {
    let number = devtools::next_call_id();
    let (tx, mut rx) = mpsc::unbounded_channel();
    waiting().insert(number, tx);
    let asked = browser.call(move |live| ask(&live.browser, number)).await;
    let answers = async {
        let (mut total, mut main) = (0, false);
        for _ in 0..asked? {
            let Ok(Some((is_main, cleared))) = tokio::time::timeout(TIMEOUT, rx.recv()).await
            else {
                break;
            };
            main |= is_main && cleared >= 0;
            total += u64::try_from(cleared).unwrap_or(0);
        }
        if main {
            Ok(total)
        } else {
            Err(EngineError::Timeout(
                "the page to clear its password fields".to_owned(),
            ))
        }
    }
    .await;
    waiting().remove(&number);
    answers
}

/// Asks each frame, and returns how many were asked. UI thread only.
fn ask(browser: &Browser, number: i32) -> usize {
    let mut ids = CefStringList::new();
    browser.frame_identifiers(Some(&mut ids));
    let mut asked = 0;
    for id in ids {
        let frame = browser.frame_by_identifier(Some(&CefString::from(id.as_str())));
        let message = process_message_create(Some(&CefString::from(CLEAR_MESSAGE)));
        let (Some(frame), Some(mut message)) = (frame, message) else {
            continue;
        };
        if let Some(args) = message.argument_list() {
            args.set_int(0, number);
        }
        frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
        asked += 1;
    }
    asked
}

/// Hands a frame's answer to the ask waiting for it. Returns true if the message was
/// one.
pub(crate) fn on_process_message(frame: Option<&Frame>, message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != CLEARED_MESSAGE {
        return false;
    }
    if let (Some(frame), Some(args)) = (frame, message.argument_list())
        && let Some(tx) = waiting().get(&args.int(0))
    {
        let _ = tx.send((frame.is_main() != 0, args.int(1)));
    }
    true
}
