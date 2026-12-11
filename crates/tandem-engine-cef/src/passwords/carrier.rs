//! The hidden page an import or the passwords page goes through.
//!
//! The password calls need a browser in the Default profile. Each opens one of
//! its own, on `about:blank` in a view that is in no window, and closes it when done.
//! So it works with no tab open, as in the welcome, and a login never passes through
//! a tab that shows a site or that an agent may take.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cef::{BrowserHost, ImplBrowser};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_engine::EngineError;
use tokio::sync::oneshot;

use crate::embed::{EmbeddedBrowser, post_to_ui};

/// The view's side. Nothing is ever seen of it.
const SIDE: f64 = 64.0;
/// Opaque white. Nothing is ever seen of it.
const BACKGROUND: u32 = 0xFFFF_FFFF;

thread_local! {
    /// The open pages. UI thread only. The browser drops before its view.
    static PAGES: RefCell<HashMap<u64, (EmbeddedBrowser, Retained<NSView>)>> =
        RefCell::new(HashMap::new());
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// An open hidden page. Closes on drop. Safe to hold on any thread.
pub(super) struct Carrier(u64);

impl Carrier {
    /// Opens a page and waits until its browser has arrived.
    pub(super) async fn open(within: Duration) -> Result<Self, EngineError> {
        // Made first, so a page that arrives too late still closes.
        let carrier = Self(NEXT.fetch_add(1, Ordering::Relaxed));
        let id = carrier.0;
        let (tx, rx) = oneshot::channel();
        if !post_to_ui(move || open_page(id, tx)) {
            return Err(EngineError::Closed);
        }
        match tokio::time::timeout(within, rx).await {
            Ok(Ok(())) => Ok(carrier),
            _ => Err(EngineError::Closed),
        }
    }

    /// Runs `f` on the page's host, on the UI thread. False if CEF is not running.
    /// `f` is dropped if the page is gone.
    pub(super) fn with_host(&self, f: impl FnOnce(&BrowserHost) + Send + 'static) -> bool {
        let id = self.0;
        post_to_ui(move || {
            PAGES.with(|p| {
                if let Some((page, _)) = p.borrow().get(&id) {
                    page.with_live(move |live| {
                        if let Some(host) = live.browser.host() {
                            f(&host);
                        }
                    });
                }
            });
        })
    }
}

impl Drop for Carrier {
    fn drop(&mut self) {
        let id = self.0;
        post_to_ui(move || {
            // Out of the map first: closing calls back into the engine.
            let page = PAGES.with(|p| p.borrow_mut().remove(&id));
            drop(page);
        });
    }
}

fn open_page(id: u64, arrived: oneshot::Sender<()>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(SIDE, SIDE));
    let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
    let Some(page) =
        EmbeddedBrowser::create_in(&view, "about:blank", BACKGROUND, Arc::new(|_| {}), None)
    else {
        return;
    };
    page.with_live(move |_| {
        // Posted, so it runs once the page has its message observer.
        post_to_ui(move || {
            let _ = arrived.send(());
        });
    });
    PAGES.with(|p| p.borrow_mut().insert(id, (page, view)));
}
