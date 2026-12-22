//! One floating window across every browser window.
//!
//! Each browser window floats its own tabs. When what floats here changes, this
//! tells the coordinator, `mac::windows`, which ends what floats in the others and
//! tells them whether a call floats.

use super::*;
use crate::mac::windows::WindowRequest;

impl State {
    /// Tells the coordinator if what floats here changed since it last heard.
    pub(super) fn pip_tell(&mut self) {
        let now = self.pip.model.floating().map(|f| (f.tab, f.call));
        if now == self.pip.told {
            return;
        }
        self.pip.told = now;
        self.request(WindowRequest::PipChanged);
        // Not every way here sends the requests afterwards.
        let weak = self.pip.controller.clone();
        crate::mac::main_queue::ticket(move |()| {
            if let Some(controller) = weak.load() {
                controller.flush_requests();
            }
        })
        .complete(());
    }

    /// What floats in this browser window: `Some(true)` for a call.
    pub(crate) fn pip_floats(&self) -> Option<bool> {
        self.pip.model.floating().map(|f| f.call)
    }

    /// Another browser window floats something now. Ends what floats here.
    pub(crate) fn pip_yield(&mut self) {
        self.pip_close_now(End::Replaced);
    }

    /// Says whether another browser window floats a call.
    pub(crate) fn pip_call_elsewhere(&mut self, call: bool) {
        self.pip.model.set_call_elsewhere(call);
    }
}
