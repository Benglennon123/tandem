//! The system web sign-in sheet, `ASWebAuthenticationSession`. macOS only.
//!
//! AuthKit loads in a sheet the system draws over the browser window, outside every
//! tandem tab, so no agent can see or drive it. The sheet catches the redirect to
//! [`crate::config::CALLBACK_SCHEME`] and hands it back. Everything runs on the main
//! thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, Message as _,
    define_class, msg_send,
};
use objc2_app_kit::NSWindow;
use objc2_authentication_services::{
    ASWebAuthenticationPresentationContextProviding, ASWebAuthenticationSession,
};
use objc2_foundation::{NSError, NSOperationQueue, NSString, NSURL};

use crate::config::CALLBACK_SCHEME;
use crate::{AccountError, Result};

/// `ASWebAuthenticationSessionErrorCodeCanceledLogin`.
const CANCELED_LOGIN: isize = 1;

/// Called once with the redirect URL, or why there is none.
pub type Done = Box<dyn FnOnce(Result<String>)>;

/// A sheet that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle(u64);

struct Live {
    session: Retained<ASWebAuthenticationSession>,
    _anchor: Retained<Anchor>,
    done: Option<Done>,
}

thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static LIVE: RefCell<HashMap<u64, Live>> = RefCell::new(HashMap::new());
}

/// Opens `url` in the sign-in sheet over `window`. `done` gets the redirect URL.
///
/// # Errors
///
/// [`AccountError::BadCallback`] when the system will not start the sheet. `done` is
/// not called then.
pub fn open(
    mtm: MainThreadMarker,
    url: &url::Url,
    window: &NSWindow,
    done: Done,
) -> Result<Handle> {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    let ns_url = NSURL::URLWithString(&NSString::from_str(url.as_str()))
        .ok_or_else(|| AccountError::BadCallback("sign-in URL".into()))?;
    let scheme = NSString::from_str(CALLBACK_SCHEME);
    // The handler may run on any queue. Hop back to the main thread by ID.
    let handler = RcBlock::new(move |redirect: *mut NSURL, error: *mut NSError| {
        // SAFETY: the system passes a valid URL or error, or null, for this call.
        let outcome = unsafe { outcome(redirect.as_ref(), error.as_ref()) };
        let outcome = RefCell::new(Some(outcome));
        let main = RcBlock::new(move || {
            if let Some(outcome) = outcome.borrow_mut().take() {
                finish(id, outcome);
            }
        });
        // SAFETY: the block only captures an ID and an owned outcome.
        unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&main) };
    });
    // SAFETY: a URL, a scheme and a block the session keeps for as long as it needs.
    // The callback-object initializer is macOS 14.4 and later. tandem runs on 11.
    #[allow(deprecated)]
    let session = unsafe {
        ASWebAuthenticationSession::initWithURL_callbackURLScheme_completionHandler(
            ASWebAuthenticationSession::alloc(),
            &ns_url,
            Some(&scheme),
            RcBlock::as_ptr(&handler),
        )
    };
    let anchor = Anchor::new(mtm, window.retain());
    // SAFETY: the anchor lives in LIVE as long as the session.
    unsafe {
        session.setPresentationContextProvider(Some(ProtocolObject::from_ref(&*anchor)));
    }
    LIVE.with(|l| {
        l.borrow_mut().insert(
            id,
            Live {
                session: session.clone(),
                _anchor: anchor,
                done: Some(done),
            },
        );
    });
    // SAFETY: the session is set up and on the main thread.
    if unsafe { session.start() } {
        tracing::info!(%id, "account sign-in sheet open");
        Ok(Handle(id))
    } else {
        LIVE.with(|l| l.borrow_mut().remove(&id));
        Err(AccountError::BadCallback(
            "the sign-in sheet did not start".into(),
        ))
    }
}

/// Closes an open sheet. Its `done` gets [`AccountError::Cancelled`].
pub fn cancel(_mtm: MainThreadMarker, handle: Handle) {
    let session = LIVE.with(|l| l.borrow().get(&handle.0).map(|e| e.session.clone()));
    if let Some(session) = session {
        // SAFETY: the session is alive in LIVE. Its handler reports the cancel.
        unsafe { session.cancel() };
    }
}

fn outcome(redirect: Option<&NSURL>, error: Option<&NSError>) -> Result<String> {
    if let Some(redirect) = redirect.and_then(|u| u.absoluteString()) {
        return Ok(redirect.to_string());
    }
    match error {
        Some(e) if e.code() == CANCELED_LOGIN => Err(AccountError::Cancelled),
        Some(e) => Err(AccountError::BadCallback(
            e.localizedDescription().to_string(),
        )),
        None => Err(AccountError::BadCallback("no reply".into())),
    }
}

fn finish(id: u64, outcome: Result<String>) {
    let entry = LIVE.with(|l| l.borrow_mut().remove(&id));
    if let Some(done) = entry.and_then(|mut e| e.done.take()) {
        done(outcome);
    }
}

struct AnchorIvars {
    window: Retained<NSWindow>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The method matches the protocol signature and
    // the ivars need no special drop handling.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemAccountSheetAnchor"]
    #[ivars = AnchorIvars]
    struct Anchor;

    unsafe impl NSObjectProtocol for Anchor {}

    unsafe impl ASWebAuthenticationPresentationContextProviding for Anchor {
        #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
        fn anchor(&self, _session: &ASWebAuthenticationSession) -> Retained<NSWindow> {
            self.ivars().window.clone()
        }
    }
);

impl Anchor {
    fn new(mtm: MainThreadMarker, window: Retained<NSWindow>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(AnchorIvars { window });
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}
