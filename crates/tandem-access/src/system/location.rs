//! Location, through Core Location.
//!
//! The manager tells its delegate whenever the answer changes, including once right
//! after it is made, on the thread that made it. Only a settled answer counts. The
//! manager stays alive after, so later asks answer at once.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_location::{CLAuthorizationStatus, CLLocationManager, CLLocationManagerDelegate};

use super::Reply;
use crate::State;

thread_local! {
    static MANAGER: RefCell<Option<(Retained<CLLocationManager>, Retained<Delegate>)>> =
        const { RefCell::new(None) };
    static WAITING: RefCell<Vec<Reply>> = const { RefCell::new(Vec::new()) };
    /// True once the manager told its delegate where location stands.
    static HEARD: Cell<bool> = const { Cell::new(false) };
}

fn from_status(status: CLAuthorizationStatus) -> State {
    match status {
        CLAuthorizationStatus::NotDetermined => State::NotAsked,
        CLAuthorizationStatus::AuthorizedAlways | CLAuthorizationStatus::AuthorizedWhenInUse => {
            State::Allowed
        }
        _ => State::Denied,
    }
}

/// The manager, made on first use.
fn manager(mtm: MainThreadMarker) -> Retained<CLLocationManager> {
    MANAGER.with(|m| {
        let mut m = m.borrow_mut();
        let (manager, _) = m.get_or_insert_with(|| {
            let delegate = Delegate::new(mtm);
            // SAFETY: plain object creation. The delegate lives beside it in MANAGER.
            let manager = unsafe { CLLocationManager::new() };
            unsafe { manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
            (manager, delegate)
        });
        manager.clone()
    })
}

/// Where location stands.
pub(super) fn state() -> State {
    let Some(mtm) = MainThreadMarker::new() else {
        return State::Unavailable;
    };
    // SAFETY: a property read on a live manager.
    from_status(unsafe { manager(mtm).authorizationStatus() })
}

/// Where location stands, once macOS has said. A new manager may read as not asked
/// before then, even when the human answered long ago.
pub(super) fn known() -> Option<State> {
    let now = state();
    HEARD.with(Cell::get).then_some(now)
}

/// Asks for location.
pub(super) fn ask(reply: Reply) {
    let now = state();
    let Some(mtm) = MainThreadMarker::new().filter(|_| now == State::NotAsked) else {
        reply.send(now);
        return;
    };
    WAITING.with(|w| w.borrow_mut().push(reply));
    // SAFETY: a plain request on a live manager. The answer comes to the delegate.
    unsafe { manager(mtm).requestWhenInUseAuthorization() };
}

define_class!(
    // SAFETY: NSObject may be subclassed. The manager calls back on the main thread,
    // which made it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemAccessLocation"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl CLLocationManagerDelegate for Delegate {
        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        fn did_change_authorization(&self, manager: &CLLocationManager) {
            // SAFETY: a property read on the manager calling us.
            let now = from_status(unsafe { manager.authorizationStatus() });
            HEARD.with(|h| h.set(true));
            if now == State::NotAsked {
                return;
            }
            tracing::info!(?now, "location access answered");
            for reply in WAITING.with(|w| std::mem::take(&mut *w.borrow_mut())) {
                reply.send(now);
            }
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
