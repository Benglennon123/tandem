//! Ghost history: back and forward show the entry as it was left, at once, at
//! any depth, while Chromium loads it again underneath. Behind
//! `TANDEM_GHOST_HISTORY`.
//!
//! A back or forward step to an entry Chromium's back/forward cache presumably
//! no longer holds covers the tab with that entry's picture (see
//! [`crate::veils::stepping`]) until the page paints. A step the cache serves
//! needs none: it is on screen in a few ms. The picture is the page's from the
//! picture book ([`crate::picture_book`]), on disk, which shows the page's top.
//! A page the human left scrolled comes back where it was, so when a tab
//! leaves the screen away from its page's top, the capture tandem takes then
//! is kept for that entry, in memory. The rules for what is kept and when it
//! goes are in [`tandem_ui_mac::model::ghost_history`]. Never for a private
//! window. Everything here runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Instant;

use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSView};
use tandem_core::flags::GHOST_HISTORY;
use tandem_core::{SessionId, TabId};
use tandem_engine_cef::embed::{BrowserHandle, PageFrame};
use tandem_ui_mac::mac::{Picture, appears_dark};
use tandem_ui_mac::model::ghost_history::cached::Presumed;
use tandem_ui_mac::model::ghost_history::{Entry, GhostHistory, Place, Seen};

/// A tab whose entries may be captured and shown.
struct Bound {
    profile: Option<SessionId>,
    /// The view its browser fills.
    view: Retained<NSView>,
    handle: BrowserHandle,
    shown: bool,
    /// The entries the back/forward cache presumably holds.
    cached: Presumed,
}

thread_local! {
    static ON: Cell<Option<bool>> = const { Cell::new(None) };
    static CACHE_SIZE: Cell<Option<usize>> = const { Cell::new(None) };
    static GHOSTS: RefCell<GhostHistory<TabId>> = RefCell::new(GhostHistory::default());
    static TABS: RefCell<HashMap<TabId, Bound>> = RefCell::new(HashMap::new());
}

/// True when ghost history is on.
pub(crate) fn on() -> bool {
    ON.with(|on| {
        let value = on.get().unwrap_or_else(|| GHOST_HISTORY.is_on());
        on.set(Some(value));
        value
    })
}

/// The back/forward cache's size per tab.
fn cache_size() -> usize {
    CACHE_SIZE.with(|size| {
        let value = size
            .get()
            .unwrap_or_else(tandem_engine_cef::back_forward_cache_size_now);
        size.set(Some(value));
        value
    })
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
    let bound = Bound {
        profile,
        view,
        handle,
        shown: false,
        cached: Presumed::new(cache_size()),
    };
    TABS.with(|t| t.borrow_mut().insert(tab, bound));
}

/// The tab's browser closed, or its tab moves to another profile. Its history
/// goes with it.
pub(crate) fn detach(tab: TabId) {
    let gone = TABS.with(|t| t.borrow_mut().remove(&tab));
    drop(gone);
    GHOSTS.with(|g| g.borrow_mut().forget_tab(&tab));
}

/// The tab came on screen or left it.
pub(crate) fn shown(tab: TabId, shown: bool) {
    TABS.with(|t| {
        if let Some(bound) = t.borrow_mut().get_mut(&tab) {
            bound.shown = shown;
        }
    });
}

/// The entry on show in the tab, read from Chromium, and how many entries its
/// history holds.
fn current_entry(tab: TabId) -> Option<(Entry, usize)> {
    let handle = TABS.with(|t| t.borrow().get(&tab).map(|b| b.handle.clone()))?;
    let history = handle.history()?;
    let entry = history.at(0)?;
    Some((Entry::new(entry.index, &entry.url), history.urls.len()))
}

/// Where a picture for the tab would show now.
fn place_of(tab: TabId) -> Option<Place> {
    TABS.with(|t| {
        let tabs = t.borrow();
        let bound = tabs.get(&tab)?;
        let size = bound.view.bounds().size;
        Some(Place {
            width: size.width,
            height: size.height,
            dark: appears_dark(&bound.view),
        })
    })
}

/// A document committed in the tab. Notes which entry is on show and which
/// the back/forward cache presumably holds now.
pub(crate) fn committed(tab: TabId) {
    let Some((entry, len)) = current_entry(tab) else {
        return;
    };
    GHOSTS.with(|g| g.borrow_mut().branched(&tab, len));
    TABS.with(|t| {
        if let Some(bound) = t.borrow_mut().get_mut(&tab) {
            bound.cached.committed(entry, len);
        }
    });
}

/// Keeps `frame`, taken from the tab while it showed `entry`, if the page was
/// away from its top. At its top, the picture book's picture stands for it.
fn taken(tab: TabId, entry: Entry, frame: &PageFrame) {
    if !Entry::new(entry.index, &frame.url).same(&entry) {
        return;
    }
    if frame.at_top {
        GHOSTS.with(|g| g.borrow_mut().forget(&tab, &entry));
        return;
    }
    let Some(place) = place_of(tab) else { return };
    let seen = Seen {
        jpeg: frame.jpeg.clone(),
        width: place.width,
        height: place.height,
        dark: place.dark,
    };
    let kb = seen.jpeg.len() >> 10;
    let index = entry.index;
    let (kept, total_kb) = GHOSTS.with(|g| {
        let mut ghosts = g.borrow_mut();
        ghosts.keep(&tab, entry, seen, Instant::now());
        (ghosts.len(), ghosts.bytes() >> 10)
    });
    tracing::debug!(%tab, index, kb, kept, total_kb, "ghost of a scrolled page kept");
}

/// The tab left the screen, captured as `frame` while showing its current
/// entry.
pub(crate) fn hidden_with(tab: TabId, frame: &PageFrame) {
    let Some((entry, _)) = current_entry(tab) else {
        return;
    };
    taken(tab, entry, frame);
}

/// The tab is about to step back, or forward with `forward`. Covers it with
/// the target entry's picture if the back/forward cache presumably no longer
/// holds that page. The page it leaves is not captured: a cached page takes
/// its place in a few ms, before any capture ends.
pub(crate) fn stepping(tab: TabId, forward: bool) {
    if !on() {
        return;
    }
    let found = TABS.with(|t| {
        let tabs = t.borrow();
        let bound = tabs.get(&tab)?;
        let history = bound.handle.history()?;
        let step = if forward { 1 } else { -1 };
        let target = history.at(step)?;
        let target = Entry::new(target.index, &target.url);
        let cached = bound.cached.holds(&target);
        // The entry after it, where a second step the same way goes.
        let next = history.at(2 * step).map(|e| e.url);
        Some((target, cached, next, bound.profile, bound.view.clone()))
    });
    let Some((target, cached, next, profile, view)) = found else {
        return;
    };
    if cached {
        tracing::debug!(%tab, index = target.index, "ghost not needed: presumed cached");
    } else {
        match picture_of(tab, profile, &target, &view) {
            Some(image) => {
                tracing::debug!(%tab, index = target.index, "ghost shown");
                crate::veils::stepping(tab, &target.url, &image, &view);
            }
            None => tracing::debug!(%tab, index = target.index, "no ghost fits"),
        }
    }
    // People walking back often step again: decode that picture ahead, off the
    // main thread, so it shows without a decode. One at a time.
    if let Some(next) = next {
        crate::picture_book::prefetch(profile, &next, Some(&view));
    }
}

/// The tab whose page `view` belongs to, if ghost history follows it.
pub(crate) fn tab_of(view: &NSView) -> Option<TabId> {
    TABS.with(|t| {
        t.borrow()
            .iter()
            .find(|(_, bound)| view.isDescendantOf(&bound.view))
            .map(|(tab, _)| *tab)
    })
}

/// The picture of the entry a step back, or forward with `forward`, would
/// show, cached by Chromium or not, and the view it covers. For a swipe.
pub(crate) fn step_picture(
    tab: TabId,
    forward: bool,
) -> Option<(Retained<NSImage>, Retained<NSView>)> {
    let (target, profile, view) = TABS.with(|t| {
        let tabs = t.borrow();
        let bound = tabs.get(&tab)?;
        let target = bound.handle.history()?.at(if forward { 1 } else { -1 })?;
        Some((
            Entry::new(target.index, &target.url),
            bound.profile,
            bound.view.clone(),
        ))
    })?;
    let image = picture_of(tab, profile, &target, &view)?;
    Some((image, view))
}

/// The picture of `entry` in the tab that fits `view`: the one kept for the
/// entry if it was left scrolled, otherwise the picture book's of its address.
fn picture_of(
    tab: TabId,
    profile: Option<SessionId>,
    entry: &Entry,
    view: &NSView,
) -> Option<Retained<NSImage>> {
    let kept = place_of(tab).and_then(|place| {
        GHOSTS.with(|g| {
            g.borrow()
                .find(&tab, entry, place, Instant::now())
                .map(|seen| seen.jpeg.clone())
        })
    });
    match kept {
        Some(jpeg) => Picture::lazy_image(&jpeg),
        None => crate::picture_book::picture_for(profile, &entry.url, view),
    }
}

/// A page committed `url`. A sign-out drops its site's pictures.
pub(crate) fn navigated(url: &str) {
    let gone = GHOSTS.with(|g| g.borrow_mut().navigated(url));
    if gone > 0 {
        tracing::debug!(gone, "ghosts dropped at a sign-out");
    }
}

/// Drops every picture, for `why`: history was cleared, or memory is short.
/// Under memory pressure Chromium empties its back/forward cache too.
pub(crate) fn forget_all(why: &'static str) {
    let kept = GHOSTS.with(|g| {
        let mut ghosts = g.borrow_mut();
        let kept = ghosts.len();
        ghosts.forget_all();
        kept
    });
    TABS.with(|t| {
        for bound in t.borrow_mut().values_mut() {
            bound.cached.emptied();
        }
    });
    if kept > 0 {
        tracing::debug!(kept, why, "ghosts dropped");
    }
}

/// Drops pictures too old to show. Called once a minute.
pub(crate) fn expire() {
    GHOSTS.with(|g| {
        let mut ghosts = g.borrow_mut();
        if !ghosts.is_empty() {
            ghosts.expire(Instant::now());
        }
    });
}
