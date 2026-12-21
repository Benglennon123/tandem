//! Script popups from embedded tabs, such as OAuth and payment sign-in. macOS only.
//!
//! A `window.open` call with window features, which CEF reports as a `NEW_POPUP`
//! disposition, becomes a real CEF popup browser. It keeps `window.opener`, so the
//! sign-in can report back to the page that opened it, and `window.close()` from the
//! popup works. CEF creates and owns the popup's small native window. This module
//! places it, attaches it above the opener's window and keeps its title bar showing
//! the page title and site.
//!
//! Every other request for a new window, such as a `target=_blank` link or a middle
//! click, still opens as a tab in the chrome through [`PageEvent::OpenTab`]. A
//! Shift-clicked link asks for a new window. It opens in a Glance through
//! [`PageEvent::Glance`].

use std::cell::RefCell;

use cef::*;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApp, NSEvent, NSEventModifierFlags, NSEventType, NSScreen, NSView, NSWindow,
    NSWindowOcclusionState, NSWindowOrderingMode,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::browsers;
use crate::embed::{PageEvent, PageEvents};
use crate::popup_rules::{self, Frame as ScreenFrame, Requested};

thread_local! {
    /// Open popup browsers. Touched only on the CEF UI thread.
    static POPUPS: RefCell<Vec<Browser>> = const { RefCell::new(Vec::new()) };
}

/// The page asking for a new window.
#[derive(Clone, Copy)]
pub(crate) struct Opener<'a> {
    /// Its events, where links that open as tabs go.
    pub(crate) events: &'a PageEvents,
    /// It is in a private window, so its popup is too.
    pub(crate) private: bool,
}

/// Decides what to do with a page's request for a new window.
///
/// Returns what CEF's `on_before_popup` should return: 0 lets CEF create a popup with
/// the `window_info` and `client` set here, 1 cancels it. CEF fills the popup's
/// `BrowserSettings` from its opener, so the popup keeps the opener's background
/// color and never flashes white before it paints.
pub(crate) fn on_before_popup(
    opener: Opener<'_>,
    target_url: Option<&CefString>,
    disposition: WindowOpenDisposition,
    user_gesture: i32,
    features: Option<&PopupFeatures>,
    window_info: Option<&mut WindowInfo>,
    client: Option<&mut Option<Client>>,
) -> i32 {
    let events = opener.events;
    let url = target_url.map(CefString::to_string).unwrap_or_default();
    if disposition != WindowOpenDisposition::NEW_POPUP {
        // A link that asked for a new tab or window. Open it as a tab in the chrome,
        // or preview it in a Glance when it was Shift-clicked.
        if !url.is_empty() {
            (events)(if wants_glance(disposition, user_gesture) {
                PageEvent::Glance(url)
            } else {
                PageEvent::OpenTab(url)
            });
        }
        return 1;
    }
    if user_gesture == 0 {
        // Like other browsers, block popups the human did not ask for.
        tracing::info!(url, "blocked popup without a user gesture");
        return 1;
    }
    let (Some(window_info), Some(client)) = (window_info, client) else {
        return 1;
    };
    let requested = requested(features);
    let (width, height) = popup_rules::content_size(&requested);
    // No parent view: CEF creates a native top level window for the popup. Its place
    // is set once the window exists, in `on_after_created`.
    *window_info = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        bounds: Rect {
            x: 0,
            y: 0,
            width: to_px(width),
            height: to_px(height),
        },
        ..Default::default()
    };
    *client = Some(PopupClient::new(events.clone(), requested, opener.private));
    tracing::info!(url, "opening popup window");
    0
}

/// Opens `url` in a sign-in popup for a FedCM request from `opener`'s page, with the
/// same profile. Unlike a script popup the page has no `window.opener` to it: the
/// identity provider reports back through FedCM. Returns the popup, made at once.
pub(crate) fn open_for_sign_in(
    opener: &Browser,
    url: &str,
    events: PageEvents,
    private: bool,
) -> Option<Browser> {
    let host = opener.host()?;
    let requested = Requested::default();
    let (width, height) = popup_rules::content_size(&requested);
    let window_info = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        bounds: Rect {
            x: 0,
            y: 0,
            width: to_px(width),
            height: to_px(height),
        },
        ..Default::default()
    };
    let mut client = PopupClient::new(events, requested, private);
    // Like any page: passkeys for the sign-in, and the tailor set.
    let mut extra = crate::passkeys::extra_info();
    crate::tailors::add_extra_info(&mut extra);
    let mut context = host.request_context();
    let popup = browser_host_create_browser_sync(
        Some(&window_info),
        Some(&mut client),
        Some(&CefString::from(url)),
        Some(&BrowserSettings::default()),
        extra.as_mut(),
        context.as_mut(),
    )?;
    // CEF knows no opener for it, so place it over the page that asked.
    place_over(&popup, &requested, window_of(opener));
    tracing::info!("opening sign-in popup");
    Some(popup)
}

/// True for a link the human Shift-clicked, which Chromium asks to open in a new
/// window. tandem previews it in a Glance over the page instead.
pub(crate) fn wants_glance(disposition: WindowOpenDisposition, user_gesture: i32) -> bool {
    disposition == WindowOpenDisposition::NEW_WINDOW && user_gesture != 0
}

/// Closes the key window's popup if `event` is Cmd+W. Returns true if it did.
///
/// The chrome's Close tab menu item targets the chrome, so without this Cmd+W in a
/// sign-in popup would close the tab behind it.
pub(crate) fn handle_close_key(event: &NSEvent) -> bool {
    let is_cmd_w = event.r#type() == NSEventType::KeyDown
        && event
            .modifierFlags()
            .intersection(NSEventModifierFlags::DeviceIndependentFlagsMask)
            == NSEventModifierFlags::Command
        && event
            .charactersIgnoringModifiers()
            .is_some_and(|c| c.to_string() == "w");
    if !is_cmd_w {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(key) = NSApp(mtm).keyWindow() else {
        return false;
    };
    let browser = POPUPS.with(|p| {
        p.borrow()
            .iter()
            .find(|popup| window_of(popup).is_some_and(|w| w == key))
            .cloned()
    });
    let Some(host) = browser.and_then(|b| b.host()) else {
        return false;
    };
    // Not forced: the page's unload handlers run, then `do_close` closes the window.
    host.close_browser(0);
    true
}

fn requested(features: Option<&PopupFeatures>) -> Requested {
    let Some(f) = features else {
        return Requested::default();
    };
    let pick = |set: i32, value: i32| (set != 0).then_some(f64::from(value));
    Requested {
        left: pick(f.x_set, f.x),
        top: pick(f.y_set, f.y),
        width: pick(f.width_set, f.width),
        height: pick(f.height_set, f.height),
    }
}

/// Points to whole pixels for CEF. Popup sizes are far below `i32::MAX`.
fn to_px(points: f64) -> i32 {
    #[allow(clippy::cast_possible_truncation)]
    let px = points.round() as i32;
    px.max(1)
}

/// The `NSView` CEF hosts a browser in, from a CEF window handle.
fn view_from_handle(handle: cef::sys::cef_window_handle_t) -> Option<Retained<NSView>> {
    let ptr = handle.cast::<NSView>();
    // SAFETY: on macOS a CEF window handle is an `NSView *`, or null. Retaining keeps
    // the view alive while we use it on the main thread.
    unsafe { Retained::retain(ptr) }
}

/// The native window holding `browser`, once it has one.
fn window_of(browser: &Browser) -> Option<Retained<NSWindow>> {
    view_from_handle(browser.host()?.window_handle())?.window()
}

/// Where a popup's window is now, for a passkey request. `None` if `browser` is no popup.
pub(crate) fn window_state(browser: &Browser) -> Option<crate::passkey_gate::PopupWindow> {
    let id = browser.identifier();
    if !POPUPS.with(|p| p.borrow().iter().any(|popup| popup.identifier() == id)) {
        return None;
    }
    let window = window_of(browser);
    Some(crate::passkey_gate::PopupWindow {
        visible: window.as_ref().is_some_and(|w| {
            w.isVisible()
                && !w.isMiniaturized()
                && w.occlusionState().contains(NSWindowOcclusionState::Visible)
        }),
        key: window.is_some_and(|w| w.isKeyWindow()),
    })
}

/// The native window of the page that opened `browser`.
fn opener_window_of(browser: &Browser) -> Option<Retained<NSWindow>> {
    view_from_handle(browser.host()?.opener_window_handle())?.window()
}

fn to_frame(rect: NSRect) -> ScreenFrame {
    ScreenFrame {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

/// Places a new popup window and attaches it above its opener's window.
fn place(browser: &Browser, requested: &Requested) {
    place_over(browser, requested, opener_window_of(browser));
}

/// Places a new popup window and attaches it above `opener`, if given.
fn place_over(browser: &Browser, requested: &Requested, opener: Option<Retained<NSWindow>>) {
    let (Some(window), Some(mtm)) = (window_of(browser), MainThreadMarker::new()) else {
        return;
    };
    window.setTitle(&NSString::from_str(""));
    let screen = opener
        .as_ref()
        .and_then(|o| o.screen())
        .or_else(|| NSScreen::mainScreen(mtm));
    let primary = NSScreen::screens(mtm).firstObject();
    if let (Some(screen), Some(primary)) = (screen, primary) {
        let current = window.frame();
        let title_bar = current.size.height - window.contentRectForFrameRect(current).size.height;
        let visible = to_frame(screen.visibleFrame());
        let opener_frame = opener.as_ref().map_or(visible, |o| to_frame(o.frame()));
        let f = popup_rules::window_frame(
            requested,
            title_bar,
            opener_frame,
            visible,
            primary.frame().size.height,
        );
        let rect = NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.width, f.height));
        window.setFrame_display(rect, true);
    }
    if let Some(opener) = opener {
        // Moves with the browser window and stays above it, so the sign-in is not lost
        // behind the page that asked for it.
        // SAFETY: both windows are live and we are on the main thread.
        unsafe { opener.addChildWindow_ordered(&window, NSWindowOrderingMode::Above) };
    }
    window.makeKeyAndOrderFront(None);
}

/// Detaches a closing popup's window from its opener's window.
fn detach(browser: &Browser) {
    let Some(window) = window_of(browser) else {
        return;
    };
    if let Some(parent) = window.parentWindow() {
        parent.removeChildWindow(&window);
    }
}

wrap_client! {
    struct PopupClient {
        events: PageEvents,
        requested: Requested,
        private: bool,
    }

    impl Client {
        // Popups block ads as their opener's tab does. See `embed::blocking`.
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(crate::embed::PopupRequests::new(self.private))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(crate::embed::PopupLoads::new(self.private))
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PopupDisplayHandler::new())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PopupLifeSpanHandler::new(
                self.events.clone(),
                self.requested,
                self.private,
            ))
        }
        // Popups such as OAuth sign-in can open dialogs and ask for permissions too.
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(crate::prompts::dialog_handler(std::sync::Arc::default()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(crate::prompts::permission_handler(std::sync::Arc::default()))
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let message = message.as_deref();
            // A human's popup has no agent of its own, but its opener may have one.
            let handled = crate::prompts::on_process_message(frame.as_deref(), message)
                || crate::sign_in_guard::browser::on_process_message(
                    browser.as_deref(),
                    &std::sync::Arc::default(),
                    message,
                );
            i32::from(handled)
        }
    }
}

wrap_display_handler! {
    struct PopupDisplayHandler {}

    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let (Some(browser), Some(title)) = (browser, title) else {
                return;
            };
            if let Some(window) = window_of(browser) {
                window.setTitle(&NSString::from_str(&title.to_string()));
            }
        }

        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            let main = frame.is_some_and(|f| f.is_main() != 0);
            let (true, Some(browser), Some(url)) = (main, browser, url) else {
                return;
            };
            if let Some(window) = window_of(browser) {
                let subtitle = popup_rules::subtitle(&url.to_string());
                window.setSubtitle(&NSString::from_str(&subtitle));
            }
        }
    }
}

wrap_life_span_handler! {
    struct PopupLifeSpanHandler {
        events: PageEvents,
        requested: Requested,
        private: bool,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: i32,
            popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // Popups are tailored like any page.
            if let Some(extra) = extra_info {
                crate::tailors::add_extra_info(extra);
            }
            // A popup's own popups and new tab links follow the same rules.
            let opener = Opener {
                events: &self.events,
                private: self.private,
            };
            on_before_popup(
                opener,
                target_url,
                target_disposition,
                user_gesture,
                popup_features,
                window_info,
                client,
            )
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else {
                return;
            };
            browsers::register_browser(browser.clone());
            place(browser, &self.requested);
            POPUPS.with(|p| p.borrow_mut().push(browser.clone()));
            crate::live::opened(crate::live::Kind::Popup);
            crate::passkey_gate::popup_arrived(browser);
            tracing::info!(browser = browser.identifier(), "popup opened");
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            // CEF owns the popup's window. Returning 0 lets it close that window, for
            // `window.close()` from script and for the window's close button alike.
            if let Some(browser) = browser {
                detach(browser);
            }
            0
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else {
                return;
            };
            let id = browser.identifier();
            POPUPS.with(|p| p.borrow_mut().retain(|popup| popup.identifier() != id));
            tracing::info!(browser = id, "popup closed");
            crate::live::closed(crate::live::Kind::Popup);
            crate::passkey_gate::forget(id);
            browsers::unregister_browser(id, crate::embed::is_quitting());
        }
    }
}
