//! One WebKit page, filling a view the app owns.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use objc2_foundation::{NSError, NSProcessInfo, NSString, NSURL, NSURLRequest, NSUUID, ns_string};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKContentWorld, WKFindConfiguration, WKFindResult,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration,
};

use super::delegate::{Delegate, Role, address};
use super::{Store, WebEvent, WebEvents, private_api};
use crate::track::{self, TrackAction};
use crate::{pip, user_agent};

/// A page's place in its history, kept while its tab is unloaded.
#[derive(Debug)]
pub struct SavedPage(Retained<AnyObject>);

/// A live WebKit page. Dropping it ends the page, its sound and its popups.
pub struct WebPage {
    web: Retained<WKWebView>,
    delegate: Retained<Delegate>,
    /// The name tandem's scripts in the page go by, which the page cannot guess.
    key: String,
}

impl std::fmt::Debug for WebPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebPage").finish_non_exhaustive()
    }
}

impl WebPage {
    /// Makes a page in `parent`, with nothing loaded. `tandem` is the app's version.
    /// `watcher` runs in each document before the page's scripts, and what it passes to
    /// its `log` function comes back as [`WebEvent::Watched`].
    #[must_use]
    pub fn new(
        parent: &NSView,
        store: &Store,
        tandem: &str,
        watcher: &str,
        events: WebEvents,
    ) -> Self {
        let mtm = MainThreadMarker::from(parent);
        let safari = private_api::safari_version().unwrap_or_else(|| {
            user_agent::safari_for_macos(
                NSProcessInfo::processInfo()
                    .operatingSystemVersion()
                    .majorVersion,
            )
        });
        let delegate = Delegate::new(events, Role::Tab, mtm);
        let key = NSUUID::UUID().UUIDString().to_string();
        // SAFETY: plain setters on a new configuration, on the main thread.
        let web = unsafe {
            let configuration = WKWebViewConfiguration::new(mtm);
            configuration.setWebsiteDataStore(&store.0);
            configuration.setApplicationNameForUserAgent(Some(&NSString::from_str(
                &user_agent::suffix(&safari, tandem),
            )));
            // The next song or episode starts without a click, as in Safari's player.
            configuration
                .setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::None);
            configuration
                .preferences()
                .setElementFullscreenEnabled(true);
            listen(
                &configuration.userContentController(),
                &delegate,
                &key,
                watcher,
            );
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                parent.bounds(),
                &configuration,
            )
        };
        web.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        delegate.watch(&web);
        parent.addSubview(&web);
        Self { web, delegate, key }
    }

    /// Loads a URL.
    pub fn load(&self, url: &str) {
        let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(url)) else {
            return;
        };
        self.delegate.asked(url);
        // SAFETY: on the main thread, as every method here.
        unsafe { self.web.loadRequest(&NSURLRequest::requestWithURL(&ns_url)) };
    }

    /// The page's URL, if it has loaded one.
    #[must_use]
    pub fn url(&self) -> Option<String> {
        address(&self.web)
    }

    /// What [`WebPage::restore`] needs to bring this page back with its history. `None`
    /// for a page that has loaded nothing: its state would restore as a blank page.
    #[must_use]
    pub fn save(&self) -> Option<SavedPage> {
        if !self.has_loaded() {
            return None;
        }
        // SAFETY: on the main thread.
        unsafe { self.web.interactionState() }.map(SavedPage)
    }

    /// True once the page has a place in its history. Until then WebKit has nothing to
    /// reload or save.
    #[must_use]
    pub fn has_loaded(&self) -> bool {
        // SAFETY: plain getters, on the main thread.
        unsafe { self.web.backForwardList().currentItem() }.is_some()
    }

    /// Loads a saved page again, with its history.
    pub fn restore(&self, saved: &SavedPage) {
        // SAFETY: the state came from another WKWebView's interactionState.
        unsafe { self.web.setInteractionState(Some(&saved.0)) };
    }

    /// Goes back.
    pub fn back(&self) {
        // SAFETY: on the main thread.
        let _ = unsafe { self.web.goBack() };
    }

    /// Goes forward.
    pub fn forward(&self) {
        // SAFETY: on the main thread.
        let _ = unsafe { self.web.goForward() };
    }

    /// Loads the page again.
    pub fn reload(&self) {
        // SAFETY: on the main thread.
        let _ = unsafe { self.web.reload() };
    }

    /// Stops loading.
    pub fn stop(&self) {
        // SAFETY: on the main thread.
        unsafe { self.web.stopLoading() };
    }

    /// Mutes or unmutes the page.
    pub fn set_muted(&self, muted: bool) {
        private_api::set_muted(&self.web, muted);
    }

    /// The page's zoom, in percent.
    #[must_use]
    pub fn zoom_percent(&self) -> u32 {
        // SAFETY: on the main thread.
        let zoom = unsafe { self.web.pageZoom() };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 1 to 1000 percent"
        )]
        let percent = (zoom * 100.0).round().clamp(1.0, 1000.0) as u32;
        percent
    }

    /// Zooms the page.
    pub fn set_zoom_percent(&self, percent: u32) {
        // SAFETY: on the main thread.
        unsafe { self.web.setPageZoom(f64::from(percent) / 100.0) };
    }

    /// Finds text and scrolls to it. WebKit does not count matches, so only a miss is
    /// reported, as [`WebEvent::NotFound`].
    pub fn find(&self, query: &str, forward: bool) {
        let events = self.delegate.events();
        let found = RcBlock::new(move |result: std::ptr::NonNull<WKFindResult>| {
            // SAFETY: WebKit passes a live result.
            if !unsafe { result.as_ref().matchFound() } {
                events(WebEvent::NotFound);
            }
        });
        // SAFETY: plain setters and a call on the main thread.
        unsafe {
            let how = WKFindConfiguration::new(MainThreadMarker::from(&*self.web));
            how.setBackwards(!forward);
            self.web.findString_withConfiguration_completionHandler(
                &NSString::from_str(query),
                Some(&how),
                &found,
            );
        }
    }

    /// Runs tandem's own script beside the page's, out of its sight, and hands over the
    /// text it ends in. Nothing is handed over if it fails or ends in something else.
    pub fn read(&self, script: &str, done: impl Fn(String) + 'static) {
        read(&self.web, script, done);
    }

    /// Runs the app's script among the page's own, where its watcher runs.
    pub fn run(&self, script: &str) {
        // SAFETY: on the main thread, with no answer asked for.
        unsafe {
            self.web
                .evaluateJavaScript_completionHandler(&NSString::from_str(script), None);
        }
    }

    /// Works the song the page plays, as a media key does.
    pub fn control_track(&self, action: TrackAction) {
        self.run(&track::act_script(&self.key, action));
    }

    /// The picture in picture window the page opened, for the app to show.
    #[must_use]
    pub fn document_view(&self) -> Option<Retained<NSView>> {
        self.delegate.document_view()
    }

    /// Closes the window the page opened, telling the page as Chrome does.
    pub fn close_document(&self) {
        self.delegate.ask_document_to_close();
    }

    /// Leaves full screen.
    pub fn exit_fullscreen(&self) {
        // SAFETY: on the main thread.
        unsafe {
            self.web
                .closeAllMediaPresentationsWithCompletionHandler(None)
        };
    }

    /// Gives the page the keyboard.
    pub fn focus(&self) {
        if let Some(window) = self.web.window() {
            window.makeFirstResponder(Some(&self.web));
        }
    }
}

/// Runs `watcher` and tandem's picture in picture in each document, and sends what they
/// say to `delegate`. The way out runs in a world of tandem's own, so the page never sees
/// a message handler.
fn listen(controller: &WKUserContentController, delegate: &Delegate, key: &str, watcher: &str) {
    let mtm = MainThreadMarker::from(delegate);
    let add = |source: &str, world: &WKContentWorld| {
        // SAFETY: plain calls on the main thread.
        unsafe {
            controller.addUserScript(
                &WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                    WKUserScript::alloc(mtm),
                    &NSString::from_str(source),
                    WKUserScriptInjectionTime::AtDocumentStart,
                    true,
                    world,
                ),
            );
        }
    };
    // SAFETY: plain calls on the main thread. The controller holds the delegate until
    // the page is dropped, which removes it.
    unsafe {
        let world = WKContentWorld::worldWithName(ns_string!("tandem"), mtm);
        controller.addScriptMessageHandler_contentWorld_name(
            ProtocolObject::from_ref(delegate),
            &world,
            &NSString::from_str(pip::HANDLER),
        );
        add(&pip::way_out(key), &world);
        add(
            &pip::page_script(key, watcher),
            &WKContentWorld::pageWorld(mtm),
        );
    }
}

/// See [`WebPage::read`].
pub(super) fn read(web: &WKWebView, script: &str, done: impl Fn(String) + 'static) {
    let answered = RcBlock::new(move |answer: *mut AnyObject, _error: *mut NSError| {
        // SAFETY: WebKit passes null or a live object.
        let text = unsafe { answer.as_ref() }.and_then(|a| a.downcast_ref::<NSString>());
        if let Some(text) = text {
            done(text.to_string());
        }
    });
    // SAFETY: on the main thread, in a world of tandem's own.
    unsafe {
        let world =
            WKContentWorld::worldWithName(ns_string!("tandem"), MainThreadMarker::from(web));
        web.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &NSString::from_str(script),
            None,
            &world,
            Some(&answered),
        );
    }
}

impl Drop for WebPage {
    fn drop(&mut self) {
        self.delegate.unwatch(&self.web);
        // Sound ends now, not when the last reference goes.
        // SAFETY: on the main thread.
        unsafe {
            self.web
                .configuration()
                .userContentController()
                .removeAllScriptMessageHandlers();
            self.web
                .setAllMediaPlaybackSuspended_completionHandler(true, None);
            self.web.stopLoading();
        }
        self.web.removeFromSuperview();
    }
}
