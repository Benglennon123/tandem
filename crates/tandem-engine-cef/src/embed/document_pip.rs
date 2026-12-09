//! The window a page opens with `documentPictureInPicture.requestWindow()`, such as
//! a call's small window with mute, camera and share buttons.
//!
//! Chromium asks for it as a popup of its own kind. Alloy has no window for one, so
//! the popup is made inside a view that belongs to no window yet. The opener's page
//! reports [`PipReport::Document`], the app puts the view in its floating window, and
//! closing it here tells the page with `pagehide`, as Chrome does. The popup is a
//! real document of the opener's, so what the page puts there works as in Chrome.
//!
//! A page has one such window at most. It closes with the page that opened it. An
//! agent's page gets none. UI thread only.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use objc2::{MainThreadMarker, MainThreadOnly as _, rc::Retained};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::*;
use crate::pip::{PipReport, VideoSize, WINDOW_SIZE};

/// One page's window.
struct Window {
    /// Tells this window from one the page opened before it.
    serial: u64,
    /// The view the popup's browser fills.
    host: Retained<NSView>,
    /// The popup, once Chromium made it.
    browser: Option<LiveBrowser>,
}

thread_local! {
    /// Open windows, by the browser ID of the page that opened them.
    static WINDOWS: RefCell<HashMap<i32, Window>> = RefCell::new(HashMap::new());
    /// The size each page last asked for, until its window is made.
    static ASKED: RefCell<HashMap<i32, VideoSize>> = RefCell::new(HashMap::new());
    /// Windows on their way out, until CEF's close call returned.
    static LEAVING: RefCell<Vec<Window>> = const { RefCell::new(Vec::new()) };
    static SERIAL: Cell<u64> = const { Cell::new(0) };
}

/// Makes room for the window a page of the human's asked for. Returns what
/// `on_before_popup` should return: 0 to let CEF make it.
pub(super) fn on_before_popup(
    opener: i32,
    events: &PageEvents,
    private: bool,
    user_gesture: i32,
    window_info: Option<&mut WindowInfo>,
    client: Option<&mut Option<Client>>,
) -> i32 {
    let (Some(window_info), Some(client), Some(mtm)) =
        (window_info, client, MainThreadMarker::new())
    else {
        return 1;
    };
    // Blink checks this too. A page cannot float a window the human did not ask for.
    if user_gesture == 0 {
        tracing::info!("picture in picture window without a user gesture refused");
        return 1;
    }
    close(opener);
    let size = ASKED
        .with(|a| a.borrow_mut().remove(&opener))
        .unwrap_or(WINDOW_SIZE);
    let frame = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(f64::from(size.width), f64::from(size.height)),
    );
    let host = NSView::initWithFrame(NSView::alloc(mtm), frame);
    let side = |v: u32| i32::try_from(v).unwrap_or(1);
    let bounds = Rect {
        x: 0,
        y: 0,
        width: side(size.width),
        height: side(size.height),
    };
    *window_info = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        ..Default::default()
    }
    .set_as_child(Retained::as_ptr(&host).cast_mut().cast(), &bounds);
    let serial = SERIAL.with(|s| {
        s.set(s.get() + 1);
        s.get()
    });
    *client = Some(DocumentClient::new(
        events.clone(),
        opener,
        serial,
        size,
        private,
    ));
    WINDOWS.with(|w| {
        w.borrow_mut().insert(
            opener,
            Window {
                serial,
                host,
                browser: None,
            },
        )
    });
    0
}

/// Reads a console message. Returns true if it was the size of the window `opener`
/// is about to ask for, which comes before the request itself.
pub(super) fn size_message(opener: i32, message: &str) -> bool {
    let Some(size) = crate::pip::parse_window(message, crate::media::marker()) else {
        return false;
    };
    ASKED.with(|a| {
        let mut asked = a.borrow_mut();
        match size {
            Some(size) => asked.insert(opener, size),
            None => asked.remove(&opener),
        }
    });
    true
}

/// The view holding `opener`'s window, for the app to put on screen.
fn view(opener: i32) -> Option<Retained<NSView>> {
    WINDOWS.with(|w| w.borrow().get(&opener).map(|w| w.host.clone()))
}

/// The browser `opener` closed. Its window closes with it.
pub(super) fn forget(opener: i32) {
    ASKED.with(|a| a.borrow_mut().remove(&opener));
    close(opener);
}

/// Closes `opener`'s window, if it has one. The page is told, the app is not.
fn close(opener: i32) {
    let window = WINDOWS.with(|w| w.borrow_mut().remove(&opener));
    if let Some(live) = window.and_then(|w| w.browser) {
        live.close();
    }
}

/// The page that opened the window is gone, so its window goes too.
pub(super) fn opener_left(opener: i32, events: &PageEvents) {
    if view(opener).is_some() {
        close(opener);
        events(PageEvent::PictureInPicture(PipReport::DocumentClosed));
    }
}

/// Window `serial` of `opener` is closing. Forgets it, and says so to the app, unless
/// [`close`] already did or the page opened another since.
fn closing(opener: i32, serial: u64, events: &PageEvents) {
    let window = WINDOWS.with(|w| {
        let mut all = w.borrow_mut();
        let current = all.get(&opener).is_some_and(|w| w.serial == serial);
        current.then(|| all.remove(&opener)).flatten()
    });
    if window.is_some() {
        events(PageEvent::PictureInPicture(PipReport::DocumentClosed));
        // CEF is in the middle of closing this browser, and freeing its view ends it.
        LEAVING.with(|l| l.borrow_mut().extend(window));
        post_to_ui(|| drop(LEAVING.with(RefCell::take)));
    }
}

impl EmbeddedBrowser {
    /// The view of the picture in picture window this page opened, after
    /// [`PipReport::Document`]. The app puts it in a window of its own.
    #[must_use]
    pub fn picture_in_picture_document(&self) -> Option<Retained<NSView>> {
        view(self.slot.live()?.id())
    }
}

impl LiveBrowser {
    /// Closes the picture in picture window this page opened. Take its view out of
    /// the app's window too: CEF finishes closing once the view is freed.
    pub fn close_picture_in_picture_document(&self) {
        close(self.id());
    }
}

wrap_client! {
    struct DocumentClient {
        events: PageEvents,
        opener: i32,
        serial: u64,
        size: VideoSize,
        private: bool,
    }

    impl Client {
        // What the window loads is blocked as in its opener's tab. See `blocking`.
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(PopupRequests::new(self.private))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PopupLoads::new(self.private))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(DocumentLifeSpan::new(
                self.events.clone(),
                self.opener,
                self.serial,
                self.size,
                self.private,
            ))
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(crate::prompts::dialog_handler(Arc::default()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(crate::prompts::permission_handler(Arc::default()))
        }

        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            i32::from(crate::prompts::on_process_message(frame.as_deref(), message.as_deref()))
        }
    }
}

wrap_life_span_handler! {
    struct DocumentLifeSpan {
        events: PageEvents,
        opener: i32,
        serial: u64,
        size: VideoSize,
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
            if let Some(extra) = extra_info {
                crate::tailors::add_extra_info(extra);
            }
            // A link in the window opens as one in its page does.
            let opener = crate::popup::Opener {
                events: &self.events,
                private: self.private,
            };
            crate::popup::on_before_popup(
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
            let Some(browser) = browser else { return };
            browsers::register_browser(browser.clone());
            crate::live::opened(crate::live::Kind::Popup);
            let live = LiveBrowser::new(browser.clone());
            let kept = !is_quitting()
                && WINDOWS.with(|w| {
                    let mut all = w.borrow_mut();
                    let window = all.get_mut(&self.opener).filter(|w| w.serial == self.serial);
                    window.map(|w| w.browser = Some(live.clone())).is_some()
                });
            if !kept {
                live.close();
                return;
            }
            live.fill_parent();
            tracing::info!(browser = live.id(), opener = self.opener, "picture in picture window created");
            (self.events)(PageEvent::PictureInPicture(PipReport::Document(self.size)));
        }

        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            closing(self.opener, self.serial, &self.events);
            // Returning 0 would close the app's window around the view. See
            // `EmbedLifeSpanHandler::do_close`.
            i32::from(!is_quitting())
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let id = browser.identifier();
            closing(self.opener, self.serial, &self.events);
            tracing::info!(browser = id, "picture in picture window closed");
            crate::live::closed(crate::live::Kind::Popup);
            browsers::unregister_browser(id, is_quitting());
        }
    }
}
