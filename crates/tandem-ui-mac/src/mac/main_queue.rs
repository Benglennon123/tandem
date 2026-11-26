//! Getting results from other threads back to the main thread.
//!
//! Work that may block, such as an import, runs on its own thread. AppKit calls some
//! completion handlers on a queue of its own. Views live on the main thread, so the
//! result has to hop back. A [`Ticket`] carries a result there and hands it to a
//! callback registered on the main thread, which may hold views and other main thread
//! state that is not `Send`.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Mutex;

use block2::RcBlock;
use objc2_foundation::NSOperationQueue;

type Callback = Box<dyn FnOnce(Box<dyn Any>)>;

thread_local! {
    /// Callbacks waiting for a result, by ticket ID. Only touched on the main thread.
    static WAITING: RefCell<(u64, HashMap<u64, Callback>)> = RefCell::new((0, HashMap::new()));
}

/// A promise to deliver one `T` to a main thread callback. It can be sent anywhere.
pub(crate) struct Ticket<T> {
    id: u64,
    _value: PhantomData<fn(T)>,
}

/// Registers `then` to run on the main thread with the value its ticket delivers.
/// Call on the main thread.
pub(crate) fn ticket<T: Send + 'static>(then: impl FnOnce(T) + 'static) -> Ticket<T> {
    let callback: Callback = Box::new(move |value| {
        if let Ok(value) = value.downcast::<T>() {
            then(*value);
        }
    });
    let id = WAITING.with(|w| {
        let (next, map) = &mut *w.borrow_mut();
        *next += 1;
        map.insert(*next, callback);
        *next
    });
    Ticket {
        id,
        _value: PhantomData,
    }
}

impl<T: Send + 'static> Ticket<T> {
    /// Sends `value` to the main thread and runs the ticket's callback there.
    pub(crate) fn complete(self, value: T) {
        let id = self.id;
        on_main(move || {
            let callback = WAITING.with(|w| w.borrow_mut().1.remove(&id));
            if let Some(callback) = callback {
                callback(Box::new(value));
            }
        });
    }
}

/// Runs `work` on a new thread, then `then` with its result on the main thread.
/// Call on the main thread.
pub(crate) fn spawn<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(T) + 'static,
) {
    let ticket = ticket(then);
    let spawned = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || ticket.complete(work()));
    if let Err(error) = spawned {
        tracing::error!(%error, name, "could not start a background thread");
    }
}

/// Runs `f` once on the main thread, from any thread.
pub(crate) fn on_main(f: impl FnOnce() + Send + 'static) {
    let slot = Mutex::new(Some(f));
    let block = RcBlock::new(move || {
        let f = slot.lock().ok().and_then(|mut f| f.take());
        if let Some(f) = f {
            f();
        }
    });
    // SAFETY: the block only captures a `Mutex` around a `Send` closure, so it is
    // sendable, as the main queue requires. The queue runs it on the main thread.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}
