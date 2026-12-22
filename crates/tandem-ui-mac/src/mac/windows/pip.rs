//! Keeps picture in picture to one floating window across every browser window.
//! The latest wins, and a floating call only gives way to a page the human asks.

use std::rc::Rc;

use super::{BrowserChrome, Shared};
use crate::model::WindowId;

/// What floats from window `from` changed. If something does, the other windows
/// end theirs.
pub(super) fn changed(shared: &Shared, from: WindowId) {
    let all = every(shared);
    let floats = all
        .iter()
        .any(|(id, c)| *id == from && c.pip_floats().is_some());
    if floats {
        for (_, chrome) in all.iter().filter(|(id, _)| *id != from) {
            chrome.pip_yield();
        }
    }
    share_calls(shared);
}

/// Tells each window whether another one floats a call.
pub(super) fn share_calls(shared: &Shared) {
    let all = every(shared);
    let call = all
        .iter()
        .find(|(_, c)| c.pip_floats() == Some(true))
        .map(|(id, _)| *id);
    for (id, chrome) in &all {
        chrome.pip_call_elsewhere(call.is_some_and(|call| call != *id));
    }
}

fn every(shared: &Shared) -> Vec<(WindowId, Rc<BrowserChrome>)> {
    let inner = shared.inner.borrow();
    let chromes = inner.chromes.iter();
    chromes.map(|(id, c)| (*id, Rc::clone(c))).collect()
}
