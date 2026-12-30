//! The content seam: how page views get into the chrome.
//!
//! The chrome owns a rounded content area. For the active tab it asks a
//! [`ContentSource`] for an `NSView`, sizes it to fill the area and keeps it
//! until the tab closes. Any `NSView` works. [`PlaceholderContent`] draws the
//! tab's title and URL. The CEF engine will supply a view that hosts a
//! Chromium browser instead.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_core::{Answer, Control, SessionId, TabId};

use super::style::{center_text, label, set_text};
use super::views::{Fill, Surface};
use crate::model::see_through::PagePoint;
use crate::model::{Command, DownloadId, FindRequest, Tab, UnloadReason};
use crate::tokens::{Color, Face, radius, text};

/// Supplies the view that shows each tab's page.
///
/// Calls arrive on the main thread while the chrome is updating. Do not call
/// back into [`super::BrowserChrome`] from inside them. Post the update instead.
pub trait ContentSource {
    /// Returns the view for a tab. Called once, when the tab is first shown.
    /// The chrome sets its frame and autoresizing mask.
    ///
    /// `profile` is the named profile the tab's space loads in, or `None` for
    /// Default. Load the page in that profile's session. When the tab's profile
    /// changes, the chrome unloads the tab and asks again.
    fn view_for_tab(
        &mut self,
        tab: &Tab,
        profile: Option<SessionId>,
        mtm: MainThreadMarker,
    ) -> Retained<NSView>;

    /// Returns the view for a web panel's page, called the first time the panel
    /// opens in this window. It loads in the Default profile, never a space's.
    /// With `mobile`, the page asks sites for their phone layout from its first
    /// request. Panel pages never reach the broker.
    fn view_for_panel(
        &mut self,
        tab: &Tab,
        _mobile: bool,
        mtm: MainThreadMarker,
    ) -> Retained<NSView> {
        self.view_for_tab(tab, None, mtm)
    }

    /// A web panel's phone layout setting changed. Switch its user agent and load
    /// the page again.
    fn set_mobile(&mut self, _tab: TabId, _mobile: bool) {}

    /// Warm the connection to `origin`, given as `https://example.com/`, in
    /// `profile`: look its host up and, with `connect`, open a connection. The
    /// command bar does this for its top match. See [`crate::model::ahead`].
    fn warm(&mut self, _origin: &str, _connect: bool, _profile: Option<SessionId>) {}

    /// The human may soon open `url` in `profile`, such as the command bar's
    /// top match. Get a picture of it ready, if one is kept.
    fn intent(&mut self, _url: &str, _profile: Option<SessionId>) {}

    /// Whether a page may load ahead now. Say no under memory pressure or in Low
    /// Power Mode.
    fn may_load_ahead(&self) -> bool {
        true
    }

    /// The view for a page loading ahead, as [`ContentSource::view_for_tab`]
    /// makes one. Until [`ContentSource::ahead_opened`], its page must hold back
    /// dialogs, popups, downloads, logins, permissions and other apps, and
    /// report the first with [`super::BrowserChrome::ahead_refused`].
    fn view_ahead(
        &mut self,
        tab: &Tab,
        profile: Option<SessionId>,
        mtm: MainThreadMarker,
    ) -> Retained<NSView> {
        self.view_for_tab(tab, profile, mtm)
    }

    /// The human opened the page loading ahead in `tab`. It is a page like any
    /// other now.
    fn ahead_opened(&mut self, _tab: TabId) {}

    /// An unloaded sidebar tab's view is about to be made off screen, so its page
    /// loads again while the pointer rests on its row. See
    /// [`crate::model::tab_ahead`].
    fn loading_ahead(&mut self, _tab: TabId) {}

    /// The human loaded a new URL in an existing tab from the command bar.
    fn navigate(&mut self, _tab: &Tab) {}

    /// The tab closed. Drop its page. A reopened tab asks for a new view.
    fn tab_closed(&mut self, _tab: TabId) {}

    /// The tab's view was just mounted in the content area. Give it focus here.
    fn tab_shown(&mut self, _tab: TabId) {}

    /// The tab's view left the content area: another tab is shown. Its page can
    /// throttle until [`ContentSource::tab_shown`].
    fn tab_hidden(&mut self, _tab: TabId) {}

    /// The human pressed a key or a mouse button in the tab's shown page. A
    /// picture standing in for the page gives way to the live one.
    fn page_input(&mut self, _tab: TabId) {}

    /// History was cleared. Drop anything kept from the pages visited.
    fn history_cleared(&mut self) {}

    /// The tab gave its page back, for `reason`. Drop its page but keep what is
    /// needed to load it again: the chrome asks [`ContentSource::view_for_tab`] when
    /// it is next shown.
    fn tab_unloaded(&mut self, tab: TabId, _reason: UnloadReason) {
        self.tab_closed(tab);
    }

    /// The process ID of the renderer that runs the tab's page, if it is loaded
    /// and known. Memory pressure unloads the tabs whose renderers are largest.
    fn tab_renderer(&self, _tab: TabId) -> Option<i32> {
        None
    }

    /// Nobody has seen the shown tab for a while, so it may unload. Ask its page for
    /// its picture, its place and whether it holds unsent input, for
    /// [`ContentSource::holds_work`] to answer from later. It stays shown.
    fn ask_before_unload(&mut self, _tab: TabId) {}

    /// True when the tab's page must not unload early: it may hold input the
    /// human has not sent, or there is no picture to show when they come back.
    /// Such a tab waits for the usual time off screen. See
    /// [`crate::model::IdleTabs::due_soon`].
    fn must_stay_live(&self, _tab: TabId) -> bool {
        true
    }

    /// True when unloading the tab's page could lose something the human left in
    /// it, such as unsent input. Such a tab stays loaded while the human is away.
    /// One with no picture may go. See [`crate::model::IdleTabs::front_away`].
    fn holds_work(&self, _tab: TabId) -> bool {
        true
    }

    /// A command for the page itself: history, reload, zoom, print or DevTools.
    /// See [`Command::is_page_command`].
    fn page_command(&mut self, _tab: TabId, _command: Command) {}

    /// Search the tab's page. Report the match count back with
    /// [`super::BrowserChrome::set_find_count`].
    fn find(&mut self, _tab: TabId, _request: &FindRequest) {}

    /// The find bar closed or its query was cleared. Clear the page's highlights.
    fn stop_finding(&mut self, _tab: TabId) {}

    /// Give the tab's page keyboard focus again, such as after the find bar closes.
    fn focus_page(&mut self, tab: TabId) {
        self.tab_shown(tab);
    }

    /// The human took over an agent's tab, by clicking or typing in its page or from
    /// the control pill, or handed it back from the pill. The app reports this to the
    /// broker.
    fn control_changed(&mut self, _tab: TabId, _control: &Control) {}

    /// The human answered the approval an agent's tab waits on, in the agent panel
    /// or on the card over the page. The app passes it to the broker.
    fn answer_approval(&mut self, _tab: TabId, _answer: Answer) {}

    /// The chrome wants to know what color the tab's page shows at `point`. The app
    /// answers with [`super::BrowserChrome::set_tab_page_color`]. No answer leaves
    /// the last one.
    fn ask_page_color(&mut self, _tab: TabId, _point: PagePoint) {}

    /// The human muted or unmuted the tab.
    fn set_muted(&mut self, _tab: TabId, _muted: bool) {}

    /// The chrome needs the tab's page to leave HTML fullscreen: you switched tabs
    /// or left the window's fullscreen.
    fn exit_fullscreen(&mut self, _tab: TabId) {}

    /// Picture in picture: the tab's page view now sits in a floating window.
    /// Lift the video over the whole page, with `letterbox`, an `0xAARRGGBB`
    /// color, around a video of another shape. See [`crate::model::pip`].
    fn show_pip(&mut self, _tab: TabId, _letterbox: u32) {}

    /// The chrome turned down the page's request for picture in picture.
    fn refuse_pip(&mut self, _tab: TabId) {}

    /// The video's floating window closed. Put the video back in its page, and
    /// pause it if `pause`.
    fn leave_pip(&mut self, _tab: TabId, _pause: bool) {}

    /// The tab's page went into a floating window, which never shows a scroll bar, or
    /// came home. Hide the page's scroll bars, or bring them back if `on`.
    fn show_scrollbars(&mut self, _tab: TabId, _on: bool) {}

    /// The human left a call's tab. Run the page's own handler for entering picture
    /// in picture, so it opens its window.
    fn enter_pip(&mut self, _tab: TabId) {}

    /// The view of the window the tab's page opened, to put on screen.
    fn pip_document_view(&self, _tab: TabId) -> Option<Retained<NSView>> {
        None
    }

    /// The floating window is done with the window the tab's page opened. Close it.
    fn close_pip_document(&mut self, _tab: TabId) {}

    /// The human pressed play or pause on the floating window.
    fn toggle_pip(&mut self, _tab: TabId) {}

    /// The human pressed a control on the music player.
    fn control_track(&mut self, _tab: TabId, _action: crate::model::music_player::TrackAction) {}

    /// The human cancelled a download from the Downloads list. The app tells the engine.
    fn cancel_download(&mut self, _id: DownloadId) {}

    /// Whether ads and trackers are blocked on the tab's site, for the tab menu and
    /// the command bar. `None` hides both actions, as for a page that is not on a
    /// web site.
    fn site_blocking(&self, _tab: &Tab) -> Option<bool> {
        None
    }

    /// The human turned blocking on or off for the tab's site. Remember it and
    /// reload the page.
    fn set_site_blocking(&mut self, _tab: &Tab, _on: bool) {}
}

struct Placeholder {
    title: Retained<NSTextField>,
    url: Retained<NSTextField>,
}

/// Each placeholder page's stand-in for the CEF browser view. Shared, so a demo can
/// draw a prompt over a page after the chrome took the source.
pub type PlaceholderBrowsers = Rc<RefCell<Vec<Retained<NSView>>>>;

/// A stand-in page: the tab's title and URL on a plain background.
#[derive(Default)]
pub struct PlaceholderContent {
    pages: HashMap<TabId, Placeholder>,
    browsers: PlaceholderBrowsers,
}

impl PlaceholderContent {
    /// Creates an empty placeholder source.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The pages' stand-ins for the CEF browser view, as they are made.
    #[must_use]
    pub fn browsers(&self) -> PlaceholderBrowsers {
        Rc::clone(&self.browsers)
    }
}

/// Size the placeholder is built at. Autoresizing keeps the text centred at any size.
const BUILD_SIZE: (f64, f64) = (800.0, 600.0);

fn centered(view: &NSView, y: f64, height: f64) {
    let width = 640.0;
    view.setFrame(NSRect::new(
        NSPoint::new((BUILD_SIZE.0 - width) / 2.0, y),
        NSSize::new(width, height),
    ));
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewMinXMargin
            | NSAutoresizingMaskOptions::ViewMaxXMargin
            | NSAutoresizingMaskOptions::ViewMinYMargin
            | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
}

impl ContentSource for PlaceholderContent {
    fn view_for_tab(
        &mut self,
        tab: &Tab,
        _profile: Option<SessionId>,
        mtm: MainThreadMarker,
    ) -> Retained<NSView> {
        let page = Surface::new(mtm, Fill::Page, 0.0);
        page.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(BUILD_SIZE.0, BUILD_SIZE.1),
        ));

        let mid = BUILD_SIZE.1 / 2.0;
        let badge = Surface::new(mtm, Fill::Badge, radius::ROW);
        badge.setFrame(NSRect::new(
            NSPoint::new((BUILD_SIZE.0 - 56.0) / 2.0, mid - 96.0),
            NSSize::new(56.0, 56.0),
        ));
        badge.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin
                | NSAutoresizingMaskOptions::ViewMaxXMargin
                | NSAutoresizingMaskOptions::ViewMinYMargin
                | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        let letter = label(
            mtm,
            &tab.badge().to_string(),
            text::HEADING,
            Face::Ui,
            Color::Ink2,
        );
        center_text(&letter);
        super::style::place_label(&letter, 0.0, 56.0, 56.0);
        badge.addSubview(&letter);
        page.addSubview(&badge);

        let title = label(
            mtm,
            &tab.display_title(),
            text::HEADING,
            Face::Ui,
            Color::Ink,
        );
        center_text(&title);
        centered(&title, mid - 24.0, 30.0);
        page.addSubview(&title);

        let url = label(mtm, &tab.url, text::BODY, Face::Ui, Color::Ink2);
        center_text(&url);
        centered(&url, mid + 12.0, 18.0);
        page.addSubview(&url);

        let hint = label(
            mtm,
            "Placeholder page. The CEF browser view plugs in here.",
            text::SMALL,
            Face::Ui,
            Color::Ink3,
        );
        center_text(&hint);
        centered(&hint, mid + 44.0, 16.0);
        page.addSubview(&hint);

        // Stands in for the CEF browser's own view, which fills the page and sits
        // above everything else in it. Prompt cards draw just above it.
        let browser = NSView::new(mtm);
        browser.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(BUILD_SIZE.0, BUILD_SIZE.1),
        ));
        browser.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        page.addSubview(&browser);
        self.browsers.borrow_mut().push(browser);

        self.pages.insert(tab.id, Placeholder { title, url });
        Retained::into_super(page)
    }

    fn navigate(&mut self, tab: &Tab) {
        if let Some(p) = self.pages.get(&tab.id) {
            set_text(&p.title, &tab.display_title());
            set_text(&p.url, &tab.url);
        }
    }

    fn tab_closed(&mut self, tab: TabId) {
        self.pages.remove(&tab);
    }
}
