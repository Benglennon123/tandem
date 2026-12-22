//! The picture in picture window a WebKit page opened, such as Spotify's miniplayer. It
//! is a view the app puts in its own floating window. The page fills it, and it goes
//! with the page.

use std::cell::Cell;

use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::NSView;
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, ns_string};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWindowFeatures};

use super::delegate::{Delegate, Role};
use crate::pip::SIZE;

pub(super) struct Document {
    web: Retained<WKWebView>,
    delegate: Retained<Delegate>,
    closed: Cell<bool>,
}

impl Document {
    /// Makes the window's page, and returns the size asked for in points.
    pub(super) fn open(
        opener: &Delegate,
        configuration: &WKWebViewConfiguration,
        features: &WKWindowFeatures,
    ) -> (Self, (u32, u32)) {
        let mtm = MainThreadMarker::from(opener);
        // SAFETY: plain getters, on the main thread.
        let (width, height) = unsafe { (features.width(), features.height()) };
        let side = |asked: Option<Retained<NSNumber>>, usual: u32| {
            asked.map_or(usual, |n| n.unsignedIntValue()).max(1)
        };
        let size = (side(width, SIZE.0), side(height, SIZE.1));
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(f64::from(size.0), f64::from(size.1)),
        );
        // SAFETY: the configuration is the one WebKit passed for this window, as it asks.
        let web = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, configuration)
        };
        let role = Role::Document(Weak::from(opener));
        let delegate = Delegate::new(opener.events(), role, mtm);
        delegate.watch(&web);
        let document = Self {
            web,
            delegate,
            closed: Cell::new(false),
        };
        (document, size)
    }

    pub(super) fn page(&self) -> Retained<WKWebView> {
        self.web.clone()
    }

    pub(super) fn view(&self) -> Retained<NSView> {
        Retained::into_super(self.web.clone())
    }

    /// Notes that `web` closed. False if it is another window's.
    pub(super) fn closes(&self, web: &WKWebView) -> bool {
        let ours = std::ptr::eq(&*self.web, web);
        if ours {
            self.closed.set(true);
        }
        ours
    }

    pub(super) fn closed(&self) -> bool {
        self.closed.get()
    }

    /// Closes it from its own script, which tells the page that opened it first.
    pub(super) fn ask_to_close(&self) {
        // SAFETY: on the main thread, with no answer asked for.
        unsafe {
            self.web
                .evaluateJavaScript_completionHandler(ns_string!("window.close()"), None);
        }
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        self.delegate.unwatch(&self.web);
        self.web.removeFromSuperview();
    }
}
