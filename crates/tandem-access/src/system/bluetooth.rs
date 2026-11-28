//! Bluetooth, through Core Bluetooth. Passkeys on a phone or a security key nearby
//! need it.
//!
//! macOS asks when tandem first makes a Bluetooth manager. The manager tells its
//! delegate once the human answers, on the main queue. It stays alive after, so
//! later asks answer at once.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_bluetooth::{
    CBCentralManager, CBCentralManagerDelegate, CBManager, CBManagerAuthorization,
};

use super::Reply;
use crate::State;

thread_local! {
    static MANAGER: RefCell<Option<(Retained<CBCentralManager>, Retained<Delegate>)>> =
        const { RefCell::new(None) };
    static WAITING: RefCell<Vec<Reply>> = const { RefCell::new(Vec::new()) };
}

/// Where Bluetooth stands.
pub(super) fn state() -> State {
    // SAFETY: a class property read.
    let auth = unsafe { CBManager::authorization_class() };
    match auth {
        CBManagerAuthorization::NotDetermined => State::NotAsked,
        CBManagerAuthorization::AllowedAlways => State::Allowed,
        _ => State::Denied,
    }
}

/// Asks for Bluetooth.
pub(super) fn ask(reply: Reply) {
    let now = state();
    let Some(mtm) = MainThreadMarker::new() else {
        reply.send(now);
        return;
    };
    if now != State::NotAsked || MANAGER.with(|m| m.borrow().is_some()) {
        if now == State::NotAsked {
            WAITING.with(|w| w.borrow_mut().push(reply));
        } else {
            reply.send(now);
        }
        return;
    }
    WAITING.with(|w| w.borrow_mut().push(reply));
    let delegate = Delegate::new(mtm);
    // SAFETY: a nil queue means the main queue, where the delegate lives.
    let manager = unsafe {
        CBCentralManager::initWithDelegate_queue(
            CBCentralManager::alloc(),
            Some(ProtocolObject::from_ref(&*delegate)),
            None,
        )
    };
    MANAGER.with(|m| *m.borrow_mut() = Some((manager, delegate)));
}

/// Answers everyone waiting, once macOS has an answer.
fn updated() {
    let now = state();
    if now == State::NotAsked {
        return;
    }
    tracing::info!(?now, "bluetooth access answered");
    for reply in WAITING.with(|w| std::mem::take(&mut *w.borrow_mut())) {
        reply.send(now);
    }
}

define_class!(
    // SAFETY: NSObject may be subclassed. The manager calls back on the main queue.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemAccessBluetooth"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl CBCentralManagerDelegate for Delegate {
        #[unsafe(method(centralManagerDidUpdateState:))]
        fn did_update_state(&self, _central: &CBCentralManager) {
            updated();
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}
