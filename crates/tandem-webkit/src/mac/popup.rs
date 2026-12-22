//! A window a WebKit page opened, such as "Continue with Google". It keeps its opener,
//! which a sign-in reports back to, and closes with its tab.

use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSBackingStoreType, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWindowFeatures};

use super::delegate::{Delegate, Role};

/// The size of a popup that asks for none, and the least one may ask for.
const SIZE: (f64, f64) = (520.0, 680.0);
const LEAST: (f64, f64) = (320.0, 320.0);

pub(super) struct Popup {
    window: Retained<NSWindow>,
    web: Retained<WKWebView>,
    delegate: Retained<Delegate>,
}

impl Popup {
    /// Opens the window. WebKit loads its page into [`Popup::page`].
    pub(super) fn open(
        opener: &Delegate,
        configuration: &WKWebViewConfiguration,
        features: &WKWindowFeatures,
    ) -> Self {
        let mtm = MainThreadMarker::from(opener);
        // SAFETY: plain getters, on the main thread.
        let (width, height) = unsafe { (features.width(), features.height()) };
        let side = |asked: Option<Retained<NSNumber>>, usual: f64, least: f64| {
            asked.map_or(usual, |n| n.doubleValue()).max(least)
        };
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(side(width, SIZE.0, LEAST.0), side(height, SIZE.1, LEAST.1)),
        );
        // SAFETY: the configuration is the one WebKit passed for this window, as it asks.
        let web = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, configuration)
        };
        let style =
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable;
        // SAFETY: a plain window, kept alive below and never released by closing.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        let role = Role::Popup(Weak::from(opener));
        let delegate = Delegate::new(opener.events(), role, mtm);
        delegate.watch(&web);
        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        window.setTitle(&NSString::new());
        window.setContentView(Some(&web));
        window.center();
        window.makeKeyAndOrderFront(None);
        Self {
            window,
            web,
            delegate,
        }
    }

    pub(super) fn page(&self) -> Retained<WKWebView> {
        self.web.clone()
    }

    pub(super) fn closed(&self) -> bool {
        !self.window.isVisible() && !self.window.isMiniaturized()
    }

    pub(super) fn close(&self) {
        self.window.setDelegate(None);
        self.window.close();
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.delegate.unwatch(&self.web);
        self.window.setDelegate(None);
        self.window.setContentView(None);
    }
}
