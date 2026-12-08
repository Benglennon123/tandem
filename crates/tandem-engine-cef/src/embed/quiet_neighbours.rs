//! Freezes hidden pages that share a renderer with a shown page, and lets them
//! run again. [`crate::share_renderers::quiet`] decides. This tells it what
//! changed and sends `Tandem.freeze`, which CEF patch 0011 answers in the browser
//! process without a DevTools session, so it marks no tab.
//!
//! Only while `TANDEM_SHARE_RENDERERS` is on. UI thread only.

use std::cell::RefCell;

use serde_json::json;

use super::*;
use crate::share_renderers::quiet::Neighbours;

/// Not a protocol method. See the module doc.
const FREEZE: &str = "Tandem.freeze";

/// The DevTools message id. The reply is not read.
const CALL: i32 = i32::MAX - 1;

thread_local! {
    static NEIGHBOURS: RefCell<Neighbours> = RefCell::new(Neighbours::default());
}

fn on() -> bool {
    tandem_core::flags::SHARE_RENDERERS.is_on()
}

/// The browser's page came on screen, or left it.
pub(super) fn shown(id: i32, shown: bool) {
    if on() {
        NEIGHBOURS.with(|n| n.borrow_mut().shown(id, shown));
        settle();
    }
}

/// An agent took the browser, or gave it back.
pub(crate) fn held(id: i32, held: bool) {
    if on() {
        NEIGHBOURS.with(|n| n.borrow_mut().held(id, held));
        settle();
    }
}

/// The browser closed.
pub(super) fn closed(id: i32) {
    if on() {
        NEIGHBOURS.with(|n| n.borrow_mut().closed(id));
        settle();
    }
}

/// Something that decides which pages share a process changed, such as a page
/// finishing loading. Freezes and thaws what that changes.
pub(super) fn settle() {
    if !on() {
        return;
    }
    let browsers = crate::browsers::all();
    let ids: Vec<i32> = browsers.iter().map(Browser::identifier).collect();
    let plan = NEIGHBOURS.with(|n| {
        n.borrow_mut().plan(
            &ids,
            |id| crate::renderer_sites::with(|frames| frames.page_process(id)),
            |id| crate::ahead::holds(id) || frame_check::holds_input(id) == Some(true),
        )
    });
    for (list, frozen) in [(&plan.freeze, true), (&plan.thaw, false)] {
        for id in list {
            let Some(host) = browsers
                .iter()
                .find(|b| b.identifier() == *id)
                .and_then(Browser::host)
            else {
                continue;
            };
            let message = crate::cdp::encode(CALL, FREEZE, json!({ "frozen": frozen }), None);
            host.send_dev_tools_message(Some(&message));
            tracing::debug!(target: "tandem::perf", what = "quiet neighbours", browser = id, frozen, "page sharing a shown page's renderer");
        }
    }
}
