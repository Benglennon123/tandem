//! Passkeys through the macOS system manager, CEF side. See ADR 0011.
//!
//! CEF has no WebAuthn hook, so a renderer shim forwards each `publicKey` request
//! here as a process message. This module adds what only the browser process knows:
//! the frame's committed URL and the top frame's URL. The page never supplies its own
//! origin. The app's [`PasskeyHost`] checks the request, runs the system sheet and
//! answers with [`reply`].
//!
//! Only the human's tabs in the chrome are flagged for the shim, and only once the app
//! has called [`install`]. Pages agents drive in their own windows never get it.
//!
//! A page loading ahead is refused here, with [`crate::ahead::Holdback::Passkey`], so
//! the chrome drops it. The app then refuses any page that is not the focused one in
//! front of the key window, since the system sheet would show over the human's work.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use cef::*;

pub(crate) mod renderer;

/// Process message the renderer sends with a request or a cancel.
const REQUEST_MESSAGE: &str = "tandem.passkeys";
/// Process message the browser sends back with the outcome.
const REPLY_MESSAGE: &str = "tandem.passkeys.reply";
/// Key in a browser's extra info that turns the shim on for it.
const EXTRA_KEY: &str = "tandem.passkeys";

/// Identifies one request: its browser, frame and the renderer's request ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PasskeyKey {
    browser: i32,
    frame: String,
    request: String,
}

impl PasskeyKey {
    /// CEF's ID for the browser that asked, as [`crate::embed::LiveBrowser::id`]
    /// reports it.
    #[must_use]
    pub fn browser(&self) -> i32 {
        self.browser
    }
}

/// A page's `navigator.credentials` call, with the URLs the browser process read.
#[derive(Debug, Clone)]
pub struct PasskeyRequest {
    /// Pass to [`reply`] when done.
    pub key: PasskeyKey,
    /// `create` or `get`.
    pub kind: String,
    /// The page's `publicKey` options, in WebAuthn JSON form.
    pub options: String,
    /// The calling frame's committed URL.
    pub frame_url: String,
    /// The main frame's committed URL.
    pub top_url: String,
}

/// What the app does with passkey requests. Called on the CEF UI thread.
pub trait PasskeyHost {
    /// Starts a request. Answer it with [`reply`], now or later.
    fn start(&self, request: PasskeyRequest);
    /// The page aborted a request. Still answer it with [`reply`].
    fn cancel(&self, key: &PasskeyKey);
}

thread_local! {
    static HOST: RefCell<Option<Rc<dyn PasskeyHost>>> = const { RefCell::new(None) };
    /// Frames waiting for a reply.
    static WAITING: RefCell<HashMap<PasskeyKey, Frame>> = RefCell::new(HashMap::new());
}

/// Turns passkeys on for tabs created from now on. Call on the UI thread.
pub fn install(host: Rc<dyn PasskeyHost>) {
    HOST.with(|h| *h.borrow_mut() = Some(host));
}

/// True once the app turned passkeys on.
pub(crate) fn installed() -> bool {
    host().is_some()
}

fn host() -> Option<Rc<dyn PasskeyHost>> {
    HOST.with(|h| h.borrow().clone())
}

/// Extra info for a new human tab: flags it for the shim when passkeys are on.
pub(crate) fn extra_info() -> Option<DictionaryValue> {
    host()?;
    let info = dictionary_value_create()?;
    info.set_bool(Some(&CefString::from(EXTRA_KEY)), 1);
    Some(info)
}

/// Answers a request. `outcome` is the page's credential JSON, or an error as
/// `{"name": ..., "message": ...}`. Does nothing if the frame has gone.
pub fn reply(key: &PasskeyKey, outcome: Result<String, String>) {
    let Some(frame) = WAITING.with(|w| w.borrow_mut().remove(key)) else {
        return;
    };
    if frame.is_valid() == 0 {
        return;
    }
    let Some(mut message) = process_message_create(Some(&CefString::from(REPLY_MESSAGE))) else {
        return;
    };
    let (ok, payload) = match &outcome {
        Ok(json) => ("1", json.as_str()),
        Err(json) => ("0", json.as_str()),
    };
    if let Some(list) = message.argument_list() {
        for (index, value) in [key.request.as_str(), ok, payload].into_iter().enumerate() {
            list.set_string(index, Some(&CefString::from(value)));
        }
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}

/// Handles a request from the renderer shim. Returns true if the message was one.
pub(crate) fn on_process_message(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != REQUEST_MESSAGE {
        return false;
    }
    let (Some(browser), Some(frame), Some(args)) = (browser, frame, message.argument_list()) else {
        return true;
    };
    let arg = |i| CefString::from(&args.string(i)).to_string();
    let key = PasskeyKey {
        browser: browser.identifier(),
        frame: CefString::from(&frame.identifier()).to_string(),
        request: arg(1),
    };
    let kind = arg(0);
    if kind != "cancel" && crate::ahead::refuse(key.browser, crate::ahead::Holdback::Passkey) {
        WAITING.with(|w| w.borrow_mut().insert(key.clone(), frame.clone()));
        reply(&key, Err(not_allowed("the document is not focused")));
        return true;
    }
    let Some(host) = host() else {
        WAITING.with(|w| w.borrow_mut().insert(key.clone(), frame.clone()));
        reply(&key, Err(not_allowed("passkeys are off in this build")));
        return true;
    };
    if kind == "cancel" {
        host.cancel(&key);
        return true;
    }
    let url_of = |f: &Frame| CefString::from(&f.url()).to_string();
    let top_url = browser.main_frame().map(|f| url_of(&f)).unwrap_or_default();
    WAITING.with(|w| w.borrow_mut().insert(key.clone(), frame.clone()));
    host.start(PasskeyRequest {
        key,
        kind,
        options: arg(2),
        frame_url: url_of(frame),
        top_url,
    });
    true
}

fn not_allowed(message: &str) -> String {
    format!(r#"{{"name":"NotAllowedError","message":"{message}"}}"#)
}
