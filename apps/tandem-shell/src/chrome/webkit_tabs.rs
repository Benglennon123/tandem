//! Streaming sites in WebKit, unless `TANDEM_STREAMING_IN_WEBKIT` is off.
//!
//! Chromium cannot play protected media in tandem, and WebKit can. So the human's tabs on
//! the sites in [`tandem_webkit::sites`] get a WebKit page, and everything else stays in
//! Chromium. A tab moves between the engines when the human goes to a page of the other
//! kind in it, and its history starts over.
//!
//! Agents' tabs always stay in Chromium, and agents cannot take a WebKit one. Sign-ins,
//! ad blocking, extensions, tailors and saved passwords are Chromium's and do not reach
//! these pages. See "DRM" in docs/media.md.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::NSView;
use tandem_core::flags::STREAMING_IN_WEBKIT;
use tandem_core::{SessionId, TabId};
use tandem_engine_cef::edge::{self, EdgePoint};
use tandem_engine_cef::embed::post_to_ui;
use tandem_engine_cef::pip;
use tandem_ui_mac::mac::BrowserChrome;
use tandem_ui_mac::model::music_player::{Position, Track, TrackAction};
use tandem_ui_mac::model::pip::{PipEvent, VideoSize};
use tandem_ui_mac::model::{Command, NavState, Tab, zoom};
use tandem_webkit::{SavedPage, Store, WebEvent, WebEvents, WebPage, sites, track};

use super::content::{PrivateSession, pip_event};
use crate::problems;

/// CEF's status for a page process that crashed, which the problem page explains.
const CRASHED: i32 = 2;

/// A tab's WebKit page, and what it loads when it is first shown.
struct WebTab {
    page: WebPage,
    waiting: Option<Waiting>,
}

enum Waiting {
    Url(String),
    Saved(SavedPage),
}

thread_local! {
    /// Every WebKit page, across windows.
    static TABS: RefCell<HashMap<TabId, WebTab>> = RefCell::default();
    /// Unloaded tabs' pages, to bring back with their history.
    static SAVED: RefCell<HashMap<TabId, SavedPage>> = RefCell::default();
}

/// True for a page that opens in WebKit on this Mac.
pub(super) fn is_for(url: &str) -> bool {
    sites::is_streaming(url) && STREAMING_IN_WEBKIT.is_on() && tandem_webkit::supported()
}

/// True if `tab` gets a WebKit page: a tab of the human's on a streaming site.
pub(super) fn takes(tab: &Tab) -> bool {
    suits(tab) && is_for(&tab.url)
}

/// [`takes`], flag and macOS version aside.
fn suits(tab: &Tab) -> bool {
    tab.agent.is_none() && sites::is_streaming(&tab.url)
}

/// True if `tab`, at `url`, belongs in WebKit. False for a tab in no window's sidebar,
/// such as one loading ahead.
pub(super) fn moves_there(chrome: &BrowserChrome, tab: TabId, url: &str) -> bool {
    is_for(url)
        && chrome
            .browser()
            .and_then(|b| b.tab(tab).map(|tab| tab.agent.is_none()))
            .unwrap_or(false)
}

/// True while `tab` has a WebKit page.
pub(super) fn holds(tab: TabId) -> bool {
    TABS.with(|t| t.borrow().contains_key(&tab))
}

/// True if `tab` has a WebKit page, or gets one when it loads. Agents cannot take it.
pub(crate) fn opens_there(tab: TabId) -> bool {
    holds(tab)
        || super::with_tab(tab, |chrome| {
            chrome
                .browser()
                .and_then(|b| b.tab(tab).map(takes))
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// Runs `f` on a tab's WebKit page. False if it has none.
pub(super) fn with(tab: TabId, f: impl FnOnce(&WebPage)) -> bool {
    TABS.with(|t| t.borrow().get(&tab).map(|web| f(&web.page)))
        .is_some()
}

/// Gives a tab a WebKit page in `view`. It loads `url` when it is first shown, so a page
/// readied under the pointer never starts to play.
pub(super) fn start(
    tab: TabId,
    view: &NSView,
    url: &str,
    private: Option<&PrivateSession>,
    profile: Option<SessionId>,
) -> bool {
    let mtm = view.mtm();
    let store = match private {
        Some(session) => Some(session.webkit(mtm)),
        None => Store::named(&tandem_core::paths::default_profile_dir(), profile, mtm),
    };
    let Some(store) = store else {
        tracing::error!(%tab, "webkit has no store for this tab");
        return false;
    };
    let page = WebPage::new(
        view,
        &store,
        env!("CARGO_PKG_VERSION"),
        &pip::watcher(),
        events_for(tab),
    );
    let waiting = SAVED
        .with(|s| s.borrow_mut().remove(&tab))
        .map_or_else(|| Waiting::Url(url.to_owned()), Waiting::Saved);
    let web = WebTab {
        page,
        waiting: Some(waiting),
    };
    let old = TABS.with(|t| t.borrow_mut().insert(tab, web));
    drop(old);
    tracing::info!(%tab, "tab opens in webkit");
    true
}

/// The tab came on screen: loads what waited and takes the keyboard. False if the tab has
/// no WebKit page.
pub(super) fn shown(tab: TabId) -> bool {
    let waiting = TABS.with(|t| t.borrow_mut().get_mut(&tab).map(|web| web.waiting.take()));
    let Some(waiting) = waiting else {
        return false;
    };
    with(tab, |page| {
        match &waiting {
            Some(Waiting::Url(url)) => page.load(url),
            Some(Waiting::Saved(saved)) => page.restore(saved),
            None => {}
        }
        page.focus();
    })
}

/// Loads `url` in the tab's WebKit page.
pub(super) fn load(tab: TabId, url: &str) {
    TABS.with(|t| {
        if let Some(web) = t.borrow_mut().get_mut(&tab) {
            web.waiting = None;
            web.page.load(url);
        }
    });
}

/// Keeps the tab's history before it unloads.
pub(super) fn save(tab: TabId) {
    let saved = TABS.with(|t| t.borrow().get(&tab).and_then(|web| web.page.save()));
    if let Some(saved) = saved {
        SAVED.with(|s| s.borrow_mut().insert(tab, saved));
    }
}

/// Ends the tab's WebKit page. False if it has none.
pub(super) fn close(tab: TabId) -> bool {
    // Dropped outside the borrow: closing reports to its delegate.
    let web = TABS.with(|t| t.borrow_mut().remove(&tab));
    if web.is_some() {
        // The page can no longer say so itself, and the tab may go on in Chromium.
        post_to_ui(move || {
            super::with_tab(tab, |chrome| pip_page_gone(chrome, tab));
        });
    }
    web.is_some()
}

/// Forgets a closed tab.
pub(super) fn forget(tab: TabId) {
    SAVED.with(|s| s.borrow_mut().remove(&tab));
}

/// Runs a page command on the tab's WebKit page. False if it has none.
pub(super) fn command(tab: TabId, command: Command) -> bool {
    with(tab, |page| match command {
        Command::Back => page.back(),
        Command::Forward => page.forward(),
        Command::Reload | Command::ReloadWithoutTailors => page.reload(),
        Command::Stop => page.stop(),
        Command::ZoomIn => page.set_zoom_percent(zoom::zoom_in(page.zoom_percent())),
        Command::ZoomOut => page.set_zoom_percent(zoom::zoom_out(page.zoom_percent())),
        Command::ZoomReset => page.set_zoom_percent(zoom::DEFAULT),
        other => tracing::debug!(command = ?other, "not in webkit tabs yet"),
    })
}

/// Reads the color the tab's page shows at `point`, for its row. False if it has no
/// WebKit page.
pub(super) fn ask_page_color(tab: TabId, point: EdgePoint, canvas: u32) -> bool {
    with(tab, |page| {
        page.read(&edge::read_script(point, canvas), move |answer| {
            if let Some(color) = edge::parse(&answer) {
                post_to_ui(move || {
                    super::with_tab(tab, |chrome| chrome.set_tab_page_color(tab, color));
                });
            }
        });
    })
}

/// The picture in picture window the tab's page opened, for tandem's floating window.
pub(super) fn document_view(tab: TabId) -> Option<Retained<NSView>> {
    TABS.with(|t| t.borrow().get(&tab)?.page.document_view())
}

/// Works the song the tab's page plays.
pub(super) fn control_track(tab: TabId, action: TrackAction) {
    with(tab, |page| {
        page.control_track(match action {
            TrackAction::Toggle => track::TrackAction::Toggle,
            TrackAction::Previous => track::TrackAction::Previous,
            TrackAction::Next => track::TrackAction::Next,
        });
    });
}

/// The tab's page went, and its video, its song and its own window with it.
fn pip_page_gone(chrome: &BrowserChrome, tab: TabId) {
    for event in [
        PipEvent::Video(None),
        PipEvent::Exit,
        PipEvent::DocumentClosed,
    ] {
        chrome.picture_in_picture(tab, event);
    }
    chrome.set_tab_track(tab, None);
}

/// Deletes the WebKit data of spaces deleted since the last launch. It runs with the flag
/// off too, so sign-ins never outlive their space. Call before any page loads.
pub(super) fn delete_dropped(profile: &Path, dropped: &[SessionId], mtm: MainThreadMarker) {
    for session in dropped {
        Store::delete(profile, *session, mtm);
    }
}

/// Sends a page's events to the window that holds its tab, outside the call that
/// raised them.
fn events_for(tab: TabId) -> WebEvents {
    Arc::new(move |event: WebEvent| {
        post_to_ui(move || {
            let Some(windows) = super::windows() else {
                return;
            };
            windows.with_tab(tab, |chrome| handle(chrome, tab, event));
        });
    })
}

fn handle(chrome: &BrowserChrome, tab: TabId, event: WebEvent) {
    // The tab may have moved to Chromium since. Its page speaks for it now.
    if !holds(tab) {
        return;
    }
    match event {
        WebEvent::Title(title) => chrome.set_tab_title(tab, &title),
        WebEvent::Address(url) => {
            chrome.set_tab_url(tab, &url);
            problems::address_changed(tab, &url);
        }
        WebEvent::Favicon(png) => chrome.set_tab_favicon(tab, png),
        WebEvent::Loading {
            loading,
            can_go_back,
            can_go_forward,
        } => {
            problems::history_changed(tab, can_go_back);
            chrome.set_tab_nav(
                tab,
                NavState {
                    loading,
                    can_go_back,
                    can_go_forward,
                },
            );
            if !loading {
                chrome.tab_painted(tab);
            }
        }
        WebEvent::Committed => {
            crate::launch::page_committed(tab);
            problems::load_started(tab);
            pip_page_gone(chrome, tab);
            chrome.tab_painted(tab);
        }
        WebEvent::Audio(playing) => chrome.set_tab_audio(tab, playing),
        WebEvent::OpenTab(url) => {
            chrome.open_tab(&url);
        }
        WebEvent::LoadFailed { url, code } => {
            crate::launch::page_failed(tab);
            problems::load_failed(tab, &url, code);
        }
        WebEvent::Crashed => {
            pip_page_gone(chrome, tab);
            problems::crashed(tab, CRASHED);
        }
        WebEvent::NotFound => chrome.set_find_count(tab, 0, 0),
        WebEvent::Watched(message) => {
            if let Some(report) = pip::read(&message) {
                chrome.picture_in_picture(tab, pip_event(report));
            }
        }
        WebEvent::Track(track) => chrome.set_tab_track(
            tab,
            Some(Track {
                title: track.title,
                artist: track.artist,
                playing: track.playing,
                previous: track.previous,
                next: track.next,
                cover: track.cover,
                position: track.position.map(|p| Position {
                    at: p.at,
                    length: p.length,
                    rate: p.rate,
                }),
            }),
        ),
        WebEvent::Cover { url, png } => chrome.set_tab_cover(tab, &url, png),
        WebEvent::Document { width, height } => {
            chrome.picture_in_picture(tab, PipEvent::Document(VideoSize { width, height }));
        }
        WebEvent::DocumentClosed => chrome.picture_in_picture(tab, PipEvent::DocumentClosed),
    }
}

#[cfg(test)]
mod tests {
    use tandem_ui_mac::model::Browser;

    use super::*;

    #[test]
    fn only_the_humans_streaming_tabs_suit_webkit() {
        let mut browser = Browser::new("Personal");
        let player = browser.open_tab("https://open.spotify.com/", "");
        let other = browser.open_tab("https://example.com/", "");
        assert!(suits(browser.tab(player).unwrap()));
        assert!(!suits(browser.tab(other).unwrap()));

        browser.take_for_agent(player, "claude").unwrap();
        assert!(!suits(browser.tab(player).unwrap()), "an agent's");
    }

    #[test]
    fn on_wherever_webkit_keeps_named_stores() {
        assert_eq!(
            is_for("https://open.spotify.com/"),
            tandem_webkit::supported()
        );
        assert!(!is_for("https://example.com/"));
    }
}
