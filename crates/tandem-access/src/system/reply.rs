//! Carries an answer from any queue back to a callback on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;

use block2::RcBlock;
use objc2_foundation::NSOperationQueue;

use crate::State;

type Done = Box<dyn FnOnce(State)>;

thread_local! {
    /// Callbacks waiting for an answer, by ID. Only touched on the main thread.
    static WAITING: RefCell<(u64, HashMap<u64, Done>)> = RefCell::new((0, HashMap::new()));
}

/// A promise to hand one [`State`] to a main thread callback. It can be sent anywhere.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reply(u64);

impl Reply {
    /// Keeps `done` on the main thread until its answer comes.
    pub(super) fn hold(done: impl FnOnce(State) + 'static) -> Self {
        let id = WAITING.with(|w| {
            let (next, map) = &mut *w.borrow_mut();
            let id = *next;
            *next += 1;
            map.insert(id, Box::new(done));
            id
        });
        Self(id)
    }

    /// Hands `state` to the callback on the main thread. Only the first answer counts.
    pub(super) fn send(self, state: State) {
        let id = self.0;
        let block = RcBlock::new(move || {
            let done = WAITING.with(|w| w.borrow_mut().1.remove(&id));
            if let Some(done) = done {
                done(state);
            }
        });
        // SAFETY: the block captures only an ID and a plain value, and the main
        // queue runs it on the main thread, where WAITING lives.
        unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
    }
}
