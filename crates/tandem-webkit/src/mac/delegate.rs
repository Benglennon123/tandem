//! Listens to one `WKWebView`: its navigations, its new windows and the properties
//! tandem's chrome shows.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::null_mut;

use block2::DynBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSEventModifierFlags, NSView, NSWindowDelegate};
use objc2_foundation::{
    NSDictionary, NSError, NSKeyValueChangeKey, NSKeyValueObservingOptions, NSNotification,
    NSObjectNSKeyValueObserverRegistration as _, NSString,
};
use objc2_web_kit::{
    WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKNavigationType, WKPermissionDecision, WKScriptMessage,
    WKScriptMessageHandler, WKSecurityOrigin, WKUIDelegate, WKUserContentController, WKWebView,
    WKWebViewConfiguration, WKWindowFeatures,
};

use super::document::Document;
use super::popup::Popup;
use super::{WebEvent, WebEvents, dialogs, favicon, picture, private_api};
use crate::failure;
use crate::moves::{self, Move, Opens, Step};
use crate::{pip, track};

/// The properties observed. Sound is private API, added when it is there.
const KEYS: [&str; 5] = ["title", "URL", "loading", "canGoBack", "canGoForward"];

/// Where the delegate's page lives.
pub(super) enum Role {
    /// A tab.
    Tab,
    /// A window a page opened. Its delegate tells the opener's when it closes.
    Popup(Weak<Delegate>),
    /// A picture in picture window a page opened and fills. It never loads anything.
    Document(Weak<Delegate>),
}

pub(super) struct Ivars {
    events: WebEvents,
    role: Role,
    popups: RefCell<Vec<Popup>>,
    /// The page's picture in picture window.
    document: RefCell<Option<Document>>,
    /// The next window the page opens is its picture in picture window.
    document_next: Cell<bool>,
    /// The address of the song's cover fetched last.
    cover: RefCell<String>,
    /// A load has started and not yet committed or failed.
    on_its_way: Cell<bool>,
    /// What the running load asked for, to name it if it fails.
    asked: RefCell<String>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemWebKitDelegate"]
    #[ivars = Ivars]
    pub(super) struct Delegate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Delegate {}

    impl Delegate {
        // SAFETY: the signature is NSKeyValueObserving's.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            key: Option<&NSString>,
            object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut c_void,
        ) {
            let web = object.and_then(|object| object.downcast_ref::<WKWebView>());
            if let (Some(key), Some(web)) = (key, web) {
                self.changed(&key.to_string(), web);
            }
        }

        // SAFETY: takes nothing and returns nothing.
        #[unsafe(method(dropClosedPopups))]
        fn drop_closed_popups(&self) {
            let closed: Vec<Popup> = self
                .ivars()
                .popups
                .borrow_mut()
                .extract_if(.., |popup| popup.closed())
                .collect();
            drop(closed);
        }

        // SAFETY: takes nothing and returns nothing.
        #[unsafe(method(dropClosedDocument))]
        fn drop_closed_document(&self) {
            let closed = self
                .ivars()
                .document
                .borrow_mut()
                .take_if(|document| document.closed());
            if closed.is_some() {
                self.tell(WebEvent::DocumentClosed);
            }
        }
    }

    // SAFETY: the signature is WKScriptMessageHandler's.
    unsafe impl WKScriptMessageHandler for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn said(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            self.heard(message);
        }
    }

    // SAFETY: every signature is WKNavigationDelegate's.
    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            web: &WKWebView,
            action: &WKNavigationAction,
            answer: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            answer.call((self.policy(web, action),));
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.ivars().on_its_way.set(true);
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.ivars().on_its_way.set(false);
            self.ivars().cover.take();
            // The window belongs to the page that opened it.
            self.drop_document();
            self.tell(WebEvent::Committed);
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, web: &WKWebView, _navigation: Option<&WKNavigation>) {
            if self.is_tab() {
                favicon::find(web, self.ivars().events.clone());
            }
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            self.ivars().on_its_way.set(false);
            // Other domains are WebKit's own, such as a load this delegate refused.
            if error.domain().to_string() != "NSURLErrorDomain" {
                return;
            }
            if let Some(code) = failure::chromium_code(error.code()) {
                let url = self.ivars().asked.borrow().clone();
                self.tell(WebEvent::LoadFailed { url, code });
            }
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn process_ended(&self, _web: &WKWebView) {
            self.ivars().on_its_way.set(false);
            self.drop_document();
            self.tell(WebEvent::Crashed);
        }
    }

    // SAFETY: every signature is WKUIDelegate's.
    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn open_window(
            &self,
            web: &WKWebView,
            configuration: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            self.new_window(web, configuration, action, features)
        }

        #[unsafe(method(webViewDidClose:))]
        fn closed(&self, web: &WKWebView) {
            match &self.ivars().role {
                Role::Tab => {}
                Role::Popup(_) => {
                    if let Some(window) = web.window() {
                        window.close();
                    }
                }
                Role::Document(opener) => {
                    if let Some(opener) = opener.load() {
                        opener.document_closed(web);
                    }
                }
            }
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(
            &self,
            web: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn()>,
        ) {
            let done = done.copy();
            dialogs::show(web, message, frame, false, move |_| done.call(()));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(
            &self,
            web: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(objc2::runtime::Bool)>,
        ) {
            let done = done.copy();
            dialogs::show(web, message, frame, true, move |ok| done.call((ok.into(),)));
        }

        // No service on the list needs the camera or microphone to play.
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn capture(
            &self,
            _web: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            answer: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            answer.call((WKPermissionDecision::Deny,));
        }
    }

    // SAFETY: the signature is NSWindowDelegate's.
    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            if let Role::Popup(opener) = &self.ivars().role
                && let Some(opener) = opener.load()
            {
                // The window is still in use while it closes.
                opener.after_this_call(sel!(dropClosedPopups));
            }
        }
    }
);

impl Delegate {
    pub(super) fn new(events: WebEvents, role: Role, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            events,
            role,
            popups: RefCell::default(),
            document: RefCell::default(),
            document_next: Cell::new(false),
            cover: RefCell::default(),
            on_its_way: Cell::new(false),
            asked: RefCell::default(),
        });
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }

    /// Starts listening. [`Delegate::unwatch`] must run before `web` goes.
    pub(super) fn watch(&self, web: &WKWebView) {
        // SAFETY: the web view holds both delegates weakly, and the owner of the web
        // view keeps this alive for as long.
        unsafe {
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            web.setUIDelegate(Some(ProtocolObject::from_ref(self)));
        }
        for key in keys(web) {
            // SAFETY: every key is observable on WKWebView, and unwatch removes it.
            unsafe {
                web.addObserver_forKeyPath_options_context(
                    self,
                    &NSString::from_str(key),
                    NSKeyValueObservingOptions::empty(),
                    null_mut(),
                );
            }
        }
    }

    pub(super) fn unwatch(&self, web: &WKWebView) {
        for key in keys(web) {
            // SAFETY: watch added this observer for the same keys.
            unsafe { web.removeObserver_forKeyPath(self, &NSString::from_str(key)) };
        }
        // SAFETY: clears weak references.
        unsafe {
            web.setNavigationDelegate(None);
            web.setUIDelegate(None);
        }
        let popups = self.ivars().popups.take();
        for popup in &popups {
            popup.close();
        }
        drop(self.ivars().document.take());
    }

    /// Runs one of this delegate's methods that takes nothing, once the call it is in
    /// has returned.
    fn after_this_call(&self, method: Sel) {
        // SAFETY: every caller passes a method of this class that takes nothing.
        let () = unsafe {
            msg_send![
                self,
                performSelector: method,
                withObject: None::<&AnyObject>,
                afterDelay: 0.0_f64
            ]
        };
    }

    /// The page's picture in picture window.
    pub(super) fn document_view(&self) -> Option<Retained<NSView>> {
        self.ivars().document.borrow().as_ref().map(Document::view)
    }

    /// Asks the picture in picture window to close itself, so the page hears of it.
    pub(super) fn ask_document_to_close(&self) {
        if let Some(document) = &*self.ivars().document.borrow() {
            document.ask_to_close();
        }
    }

    /// The window `web` shows closed. One that took its place stays.
    fn document_closed(&self, web: &WKWebView) {
        let ours = self
            .ivars()
            .document
            .borrow()
            .as_ref()
            .is_some_and(|document| document.closes(web));
        if ours {
            self.after_this_call(sel!(dropClosedDocument));
        }
    }

    /// Ends the picture in picture window with the page that opened it.
    fn drop_document(&self) {
        let document = self.ivars().document.take();
        if document.is_some() {
            self.tell(WebEvent::DocumentClosed);
        }
    }

    /// Takes a message from the tab's own scripts. A popup shares them, and is ignored.
    fn heard(&self, message: &WKScriptMessage) {
        // SAFETY: plain getters, on the main thread.
        let (web, body) = unsafe { (message.webView(), message.body()) };
        // SAFETY: a plain getter, on the main thread.
        let ours = web
            .and_then(|web| unsafe { web.navigationDelegate() })
            .is_some_and(|to| std::ptr::addr_eq(Retained::as_ptr(&to), std::ptr::from_ref(self)));
        let Some(text) = body.downcast_ref::<NSString>().filter(|_| ours) else {
            return;
        };
        let text = text.to_string();
        if text == pip::WINDOW_NEXT {
            self.ivars().document_next.set(true);
        } else if let Some(track) = track::read(&text) {
            let url = track.cover.clone();
            self.tell(WebEvent::Track(track));
            self.fetch_cover(url);
        } else {
            self.tell(WebEvent::Watched(text));
        }
    }

    /// Fetches a song's cover, once for songs that share it.
    fn fetch_cover(&self, url: String) {
        if !self.is_tab() || *self.ivars().cover.borrow() == url {
            return;
        }
        self.ivars().cover.replace(url.clone());
        if url.is_empty() {
            return;
        }
        let events = self.events();
        picture::fetch(&url.clone(), move |png| {
            events(WebEvent::Cover {
                url: url.clone(),
                png,
            });
        });
    }

    pub(super) fn events(&self) -> WebEvents {
        self.ivars().events.clone()
    }

    /// Remembers what the app asked to load, to name it if it fails.
    pub(super) fn asked(&self, url: &str) {
        url.clone_into(&mut self.ivars().asked.borrow_mut());
    }

    fn is_tab(&self) -> bool {
        matches!(self.ivars().role, Role::Tab)
    }

    /// Reports a tab's event. A popup has no tab to report for.
    fn tell(&self, event: WebEvent) {
        if self.is_tab() {
            (self.ivars().events)(event);
        }
    }

    fn new_window(
        &self,
        web: &WKWebView,
        configuration: &WKWebViewConfiguration,
        action: &WKNavigationAction,
        features: &WKWindowFeatures,
    ) -> Option<Retained<WKWebView>> {
        let to = target(action);
        if self.ivars().document_next.take() && to.is_empty() {
            let (document, (width, height)) = Document::open(self, configuration, features);
            let page = document.page();
            let old = self.ivars().document.replace(Some(document));
            drop(old);
            self.tell(WebEvent::Document { width, height });
            return Some(page);
        }
        // SAFETY: plain getters, on the main thread.
        let link = unsafe { is_link(action) };
        if moves::opens(address(web).as_deref(), &to, link) == Opens::Tab {
            (self.ivars().events)(WebEvent::OpenTab(to));
            return None;
        }
        let popup = Popup::open(self, configuration, features);
        let page = popup.page();
        self.ivars().popups.borrow_mut().push(popup);
        Some(page)
    }

    fn policy(&self, web: &WKWebView, action: &WKNavigationAction) -> WKNavigationActionPolicy {
        // SAFETY: plain getters, on the main thread.
        let (frame, from, link, command) = unsafe {
            (
                action.targetFrame().map(|frame| frame.isMainFrame()),
                address(web),
                is_link(action),
                action
                    .modifierFlags()
                    .contains(NSEventModifierFlags::Command),
            )
        };
        let to = target(action);
        match frame {
            // A frame inside the page is the page's business.
            Some(false) => return WKNavigationActionPolicy::Allow,
            // A new window: open_window decides.
            None if !command => return WKNavigationActionPolicy::Allow,
            _ => {}
        }
        let in_document = matches!(self.ivars().role, Role::Document(_));
        if in_document && !link {
            // It opens blank and its opener fills it.
            return if to.is_empty() || to == "about:blank" {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            };
        }
        let step = Step {
            from: from.as_deref(),
            to: &to,
            link,
            command,
            redirect: self.ivars().on_its_way.get(),
        };
        let verdict = match moves::decide(step) {
            // A picture in picture window never loads a page itself.
            Move::Refuse => Move::Refuse,
            _ if in_document => Move::NewTab,
            verdict => verdict,
        };
        // A popup is part of a sign-in or the like: its links stay in it.
        if verdict == Move::Refuse || (verdict == Move::NewTab && (self.is_tab() || in_document)) {
            if verdict == Move::NewTab {
                (self.ivars().events)(WebEvent::OpenTab(to));
            }
            return WKNavigationActionPolicy::Cancel;
        }
        self.asked(&to);
        WKNavigationActionPolicy::Allow
    }

    fn changed(&self, key: &str, web: &WKWebView) {
        // SAFETY: plain getters, on the main thread.
        unsafe {
            if !self.is_tab() {
                // A popup says whose page it is, never what the page calls itself. A
                // picture in picture window is in the app's own window, which it leaves be.
                if matches!(self.ivars().role, Role::Popup(_))
                    && let Some(window) = web.window()
                {
                    let host = web.URL().and_then(|url| url.host()).unwrap_or_default();
                    window.setTitle(&host);
                }
                return;
            }
            match key {
                "title" => {
                    let title = web.title().map(|t| t.to_string()).unwrap_or_default();
                    if !title.is_empty() {
                        self.tell(WebEvent::Title(title));
                    }
                }
                "URL" => {
                    if let Some(url) = address(web) {
                        self.tell(WebEvent::Address(url));
                    }
                }
                private_api::PLAYING_AUDIO => {
                    self.tell(WebEvent::Audio(private_api::plays_audio(web)));
                }
                _ => self.tell(WebEvent::Loading {
                    loading: web.isLoading(),
                    can_go_back: web.canGoBack(),
                    can_go_forward: web.canGoForward(),
                }),
            }
        }
    }
}

fn keys(web: &WKWebView) -> impl Iterator<Item = &'static str> {
    let audio = private_api::reports_audio(web).then_some(private_api::PLAYING_AUDIO);
    KEYS.into_iter().chain(audio)
}

/// The page's URL. `None` for a view that has loaded nothing.
pub(super) fn address(web: &WKWebView) -> Option<String> {
    // SAFETY: a plain getter, on the main thread.
    let url = unsafe { web.URL() }?.absoluteString()?.to_string();
    (!url.is_empty()).then_some(url)
}

fn target(action: &WKNavigationAction) -> String {
    // SAFETY: a plain getter, on the main thread.
    unsafe { action.request() }
        .URL()
        .and_then(|url| url.absoluteString())
        .map(|url| url.to_string())
        .unwrap_or_default()
}

/// # Safety
/// Call on the main thread.
unsafe fn is_link(action: &WKNavigationAction) -> bool {
    unsafe { action.navigationType() == WKNavigationType::LinkActivated }
}
