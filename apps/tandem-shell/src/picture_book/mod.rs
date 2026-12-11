//! The picture book: a page opened again shows as it looked on an earlier visit,
//! at once, until the live page paints. Pictures are kept on disk in the
//! profile, by address. Behind `TANDEM_PICTURE_BOOK`. See
//! `docs/adr/0072-seen-frames-are-kept-on-disk.md`.
//!
//! A page shown in a human tab is captured a moment after it finishes loading,
//! if it is still at its top, and when its tab leaves the screen at its top.
//! When a tab later opens that address afresh, by a link, the command bar or a
//! bookmark, or a tab's page loads again, its veil shows the picture (see
//! [`crate::veils`]). An intent to go somewhere, such as the command bar's top
//! match or a link under the pointer, decodes its picture ahead on another
//! thread, so the show costs the main thread nothing.
//!
//! The rules for what is kept, where it may show and when it goes are in
//! [`tandem_picture_book::Index`]. The capture refuses private windows, agents'
//! tabs, `no-store` pages and pages with a secret field in use, as last frames
//! do. Everything here runs on the main thread.
//!
//! Calls for other features: [`picture_for`] gives the picture of an address for
//! a view, and [`prefetch`] decodes it ahead.

mod book;
mod worker;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSView};
use tandem_core::flags::PICTURE_BOOK;
use tandem_core::{SessionId, TabId};
use tandem_engine_cef::embed::{BrowserHandle, PageFrame, post_to_ui_after};
use tandem_picture_book::{Fit, key_of, tab_key_of};
use tandem_ui_mac::mac::appears_dark;
use tandem_ui_mac::model::last_frame::{is_sign_out, site_of};

/// How long after a page finishes loading it is captured, so late images and
/// fonts are in the picture.
const SETTLE: Duration = Duration::from_millis(300);

/// A tab whose pages may be captured or covered.
struct Bound {
    profile: Option<SessionId>,
    /// The view its browser fills.
    view: Retained<NSView>,
    handle: BrowserHandle,
    shown: bool,
    /// Counts loads, so a capture planned for an older load is dropped.
    load: u64,
}

thread_local! {
    static ON: Cell<Option<bool>> = const { Cell::new(None) };
    static TABS: RefCell<HashMap<TabId, Bound>> = RefCell::new(HashMap::new());
    /// Tabs with a picture of their own, and the profile it is kept in.
    static TAB_PICTURES: RefCell<HashMap<TabId, Option<SessionId>>> = RefCell::new(HashMap::new());
}

/// True when the picture book is on.
pub(crate) fn on() -> bool {
    ON.with(|on| {
        let value = on.get().unwrap_or_else(|| PICTURE_BOOK.is_on());
        on.set(Some(value));
        value
    })
}

/// Opens the book, so its index is read before the first page needs it.
/// Pictures of the profiles in `dropped`, deleted at this launch, go with them.
pub(crate) fn open(dropped: &[SessionId]) {
    if on() {
        book::open(dropped.iter().map(SessionId::to_string).collect());
    }
}

/// The key a page's picture is kept under in `profile`.
fn key(profile: Option<SessionId>, url: &str) -> Option<String> {
    let profile = profile.map(|p| p.to_string()).unwrap_or_default();
    key_of(&profile, url)
}

/// The key of `tab`'s own picture in `profile`.
fn tab_key(profile: Option<SessionId>, tab: TabId) -> String {
    let profile = profile.map(|p| p.to_string()).unwrap_or_default();
    tab_key_of(&profile, &tab.to_string())
}

/// Where a picture would show in `view`: its size and appearance.
fn fit_of(view: &NSView) -> Fit {
    let size = view.bounds().size;
    Fit {
        width: size.width,
        height: size.height,
        dark: appears_dark(view),
    }
}

/// A human tab in a normal window has a browser filling `view`, in `profile`.
pub(crate) fn attach(
    tab: TabId,
    profile: Option<SessionId>,
    view: Retained<NSView>,
    handle: BrowserHandle,
) {
    if !on() {
        return;
    }
    book::open(Vec::new());
    let bound = Bound {
        profile,
        view,
        handle,
        shown: false,
        load: 0,
    };
    TABS.with(|t| t.borrow_mut().insert(tab, bound));
}

/// The tab's browser closed.
pub(crate) fn detach(tab: TabId) {
    let gone = TABS.with(|t| t.borrow_mut().remove(&tab));
    drop(gone);
}

/// The tab came on screen or left it.
pub(crate) fn shown(tab: TabId, shown: bool) {
    TABS.with(|t| {
        if let Some(bound) = t.borrow_mut().get_mut(&tab) {
            bound.shown = shown;
        }
    });
}

/// The tab's profile and where a picture would show in it now.
fn place_of(tab: TabId) -> Option<(Option<SessionId>, Fit, Retained<NSView>)> {
    TABS.with(|t| {
        let tabs = t.borrow();
        let bound = tabs.get(&tab)?;
        Some((bound.profile, fit_of(&bound.view), bound.view.clone()))
    })
}

/// Keeps `frame`, taken from the tab, if it shows its page's top.
pub(crate) fn taken(tab: TabId, frame: &PageFrame) {
    if !frame.at_top {
        return;
    }
    let Some((profile, fit, _)) = place_of(tab) else {
        return;
    };
    let Some(key) = key(profile, &frame.url) else {
        return;
    };
    tracing::debug!(
        %tab,
        kb = frame.jpeg.len() >> 10,
        width = fit.width,
        height = fit.height,
        dark = fit.dark,
        "picture taken"
    );
    book::keep(&key, frame.jpeg.clone(), fit, site_of(&frame.url));
}

/// Keeps `frame` as the tab's own picture, wherever its page was scrolled, for
/// when it comes back after unloading. With `TANDEM_ONE_LIVE_PAGE` this takes
/// the place of the last frame kept in memory. Returns false if it was not
/// kept: the book is off or the tab is not bound.
pub(crate) fn keep_tab(tab: TabId, frame: &PageFrame) -> bool {
    if !on() {
        return false;
    }
    let Some((profile, fit, _)) = place_of(tab) else {
        return false;
    };
    tracing::debug!(%tab, kb = frame.jpeg.len() >> 10, "tab picture taken");
    TAB_PICTURES.with(|t| t.borrow_mut().insert(tab, profile));
    book::keep(
        &tab_key(profile, tab),
        frame.jpeg.clone(),
        fit,
        site_of(&frame.url),
    );
    true
}

/// True when the tab has its own picture to show if it unloads.
pub(crate) fn has_tab_picture(tab: TabId) -> bool {
    let profile = TAB_PICTURES.with(|t| t.borrow().get(&tab).copied());
    on() && profile.is_some_and(|profile| book::has(&tab_key(profile, tab)))
}

/// The tab's own picture in `profile`, for a new browser filling `view`.
pub(crate) fn tab_picture(
    profile: Option<SessionId>,
    tab: TabId,
    view: &NSView,
) -> Option<Retained<NSImage>> {
    if !on() {
        return None;
    }
    book::image(&tab_key(profile, tab), fit_of(view))
}

/// The tab closed or moved profile: its own picture goes.
pub(crate) fn forget_tab(tab: TabId) {
    let profile = TAB_PICTURES.with(|t| t.borrow_mut().remove(&tab));
    if let Some(profile) = profile {
        book::forget(&tab_key(profile, tab));
    }
}

/// The tab's page finished loading. Captures it a moment later if it is still
/// shown, on the same load, and has no fresh picture.
pub(crate) fn loaded(tab: TabId) {
    let load = TABS.with(|t| {
        let mut tabs = t.borrow_mut();
        let bound = tabs.get_mut(&tab)?;
        bound.load += 1;
        Some(bound.load)
    });
    let Some(load) = load else { return };
    post_to_ui_after(SETTLE, move || capture(tab, load));
}

/// Captures the tab's page for load `load`, if that is still worth it.
fn capture(tab: TabId, load: u64) {
    let handle = TABS.with(|t| {
        let tabs = t.borrow();
        let bound = tabs.get(&tab)?;
        (bound.shown && bound.load == load).then(|| (bound.handle.clone(), bound.profile))
    });
    let Some((handle, profile)) = handle else {
        return;
    };
    let Some(url) = handle.url() else { return };
    let Some(key) = key(profile, &url) else {
        return;
    };
    if !book::wants(&key) {
        return;
    }
    handle.capture_at_top(move |frame| match frame {
        Some(frame) => taken(tab, &frame),
        None => tracing::debug!(%tab, "picture not taken: refused or scrolled"),
    });
}

/// The picture to show while the tab opens `url` afresh, if one fits, and the
/// view it covers.
pub(crate) fn cover_for(tab: TabId, url: &str) -> Option<(Retained<NSImage>, Retained<NSView>)> {
    if !on() {
        return None;
    }
    let (profile, fit, view) = place_of(tab)?;
    let image = book::image(&key(profile, url)?, fit);
    if image.is_none() {
        tracing::debug!(
            %tab,
            width = fit.width,
            height = fit.height,
            dark = fit.dark,
            "no picture fits"
        );
    }
    Some((image?, view))
}

/// The view the tab's browser fills, if the tab has one, for sizing a picture
/// for a view not yet laid out.
pub(crate) fn view_of(tab: TabId) -> Option<Retained<NSView>> {
    TABS.with(|t| t.borrow().get(&tab).map(|bound| bound.view.clone()))
}

/// The picture of `url` in `profile` that fits `view`, if one is kept. For a
/// page about to load in `view`: a new tab, a tab loading again, or a history
/// step. Never call it for a private window.
pub(crate) fn picture_for(
    profile: Option<SessionId>,
    url: &str,
    view: &NSView,
) -> Option<Retained<NSImage>> {
    if !on() {
        return None;
    }
    book::image(&key(profile, url)?, fit_of(view))
}

/// The human may soon open `url` in `profile`, in a view like `view` if one
/// is given: decodes its picture ahead, off the main thread, so showing it
/// costs the main thread no decode.
pub(crate) fn prefetch(profile: Option<SessionId>, url: &str, view: Option<&NSView>) {
    if !on() {
        return;
    }
    if let Some(key) = key(profile, url) {
        book::prefetch(&key, view.map(fit_of));
    }
}

/// The human may soon open `url` in the tab, such as a link under the pointer.
pub(crate) fn prefetch_for_tab(tab: TabId, url: &str) {
    if !on() || url.is_empty() {
        return;
    }
    let Some((profile, fit, _)) = place_of(tab) else {
        return;
    };
    if let Some(key) = key(profile, url) {
        book::prefetch(&key, Some(fit));
    }
}

/// A page committed `url`. A sign-out drops its site's pictures.
pub(crate) fn navigated(url: &str) {
    if !on() || !is_sign_out(url) {
        return;
    }
    let Some(site) = site_of(url) else { return };
    let gone = book::forget_site(&site);
    if gone > 0 {
        tracing::debug!(gone, "pictures dropped at a sign-out");
    }
}

/// History was cleared: drops every picture and deletes the book's folder.
pub(crate) fn forget_all(why: &'static str) {
    if !on() {
        return;
    }
    let gone = book::forget_all();
    tracing::debug!(gone, why, "picture book cleared");
}

/// Memory is short: drops what the book holds in memory. Pictures on disk stay.
pub(crate) fn memory_pressure() {
    if on() {
        book::drop_decoded();
    }
}

/// Drops pictures too old to show. Called once a minute.
pub(crate) fn expire() {
    if on() {
        book::expire();
    }
}
