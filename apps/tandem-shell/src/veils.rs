//! Veils over new browsers, so a page in dark mode never flashes light.
//!
//! Each browser gets a [`PageVeil`] when it is made. The veil lifts when the
//! first real page commits or fails. A blank tab keeps it, so it shows the page
//! sheet and not Chromium's light canvas. A tab loading again with its last
//! frame (see [`crate::last_frames`]) shows that frame instead, until the page
//! first paints, finishes loading or fails. If the page is late the frame dims,
//! then gives way to the sheet. A press, scroll or key on it gives way at once.
//! The timings are in [`tandem_ui_mac::model::last_frame`].
//!
//! A tab opening a page afresh can also be covered with that page's picture
//! from the picture book (see [`crate::picture_book`]), over the page it is
//! leaving. That veil lifts the same way, except that giving way shows the page
//! being left, not the sheet. A new browser with no last frame shows its page's
//! picture over the sheet, if the book has one. Everything runs on the main
//! thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _, Message as _};
use objc2_app_kit::{NSImage, NSView};
use tandem_core::TabId;
use tandem_engine_cef::embed::post_to_ui_after;
use tandem_ui_mac::mac::PageVeil;
use tandem_ui_mac::model::last_frame::{GIVE_UP_AFTER, Look, STALE_AFTER};

/// What a veil covers the tab with.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cover {
    /// The page sheet, or the tab's last frame over it, on a new browser.
    New,
    /// The picture of `url`, which the tab is opening. With `over_live`, the
    /// tab still shows the page it is leaving under it.
    Seen { url: String, over_live: bool },
}

/// A tab's veil.
struct Veil {
    veil: PageVeil,
    /// Tells this veil from a later one on the same tab, for timers.
    id: u64,
    /// A real page committed under it.
    committed: bool,
    cover: Cover,
}

/// A new veil's id.
fn next_id() -> u64 {
    NEXT.with(|n| {
        n.set(n.get() + 1);
        n.get()
    })
}

/// Dims, then drops, the frame on veil `id` while the live page is late.
fn start_timers(tab: TabId, id: u64) {
    for after in [STALE_AFTER, GIVE_UP_AFTER] {
        post_to_ui_after(after, move || timed(tab, id, Look::after(after)));
    }
}

thread_local! {
    static VEILS: RefCell<HashMap<TabId, Veil>> = RefCell::new(HashMap::new());
    /// Frames over the views of tabs that unloaded on screen while the human was
    /// away. Apart from `VEILS`, so no late event of the old page lifts one.
    static RESTING: RefCell<HashMap<TabId, PageVeil>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u64> = const { Cell::new(0) };
    /// The view each tab's browser fills, kept to cover a tab brought back.
    static VIEWS: RefCell<HashMap<TabId, Retained<NSView>>> = RefCell::new(HashMap::new());
}

/// The view `tab`'s browser fills, if it has one.
pub(crate) fn view_of(tab: TabId) -> Option<Retained<NSView>> {
    VIEWS.with(|v| v.borrow().get(&tab).cloned())
}

/// True for a URL that shows nothing: the page sheet should stay.
fn is_blank(url: &str) -> bool {
    url.is_empty() || url == "about:blank"
}

/// Covers `view`, the one the tab's new browser fills, with the tab's last
/// frame if one was kept, else with `picture`, a picture of the page it opens,
/// asked for only when there is no last frame. Replaces any older veil.
pub(crate) fn cover(
    tab: TabId,
    view: &NSView,
    mtm: MainThreadMarker,
    picture: impl FnOnce() -> Option<Retained<NSImage>>,
) {
    VIEWS.with(|v| v.borrow_mut().insert(tab, view.retain()));
    let id = next_id();
    let veil = if let Some(jpeg) = crate::last_frames::take(tab) {
        start_timers(tab, id);
        crate::chrome::served::covered(tab);
        PageVeil::cover_with_frame(mtm, view, &jpeg, move || reveal(tab))
    } else if let Some(image) = picture() {
        tracing::debug!(%tab, "picture shown on a new browser");
        start_timers(tab, id);
        crate::chrome::served::covered(tab);
        PageVeil::cover_with_image(mtm, view, &image, move || reveal(tab))
    } else {
        PageVeil::cover(mtm, view)
    };
    let veil = Veil {
        veil,
        id,
        committed: false,
        cover: Cover::New,
    };
    let old = VEILS.with(|v| v.borrow_mut().insert(tab, veil));
    drop(old);
    stop_resting(tab);
}

/// The tab unloaded while on screen, with nobody there to see it. Its empty
/// `view` keeps its last frame, so the window never comes back blank in the
/// moment before the tab loads again in a new view, which [`cover`] covers.
pub(crate) fn rest(tab: TabId, view: &NSView) {
    let Some(jpeg) = crate::last_frames::take(tab) else {
        return;
    };
    let veil = PageVeil::cover_with_frame(view.mtm(), view, &jpeg, || {});
    let old = RESTING.with(|r| r.borrow_mut().insert(tab, veil));
    drop(old);
}

fn stop_resting(tab: TabId) {
    let gone = RESTING.with(|r| r.borrow_mut().remove(&tab));
    drop(gone);
}

/// Drops the frames of resting tabs whose last frame is gone, as when it grew too
/// old or history was cleared. The sheet shows instead. Called once a minute.
pub(crate) fn expire_resting() {
    RESTING.with(|r| {
        for (tab, veil) in r.borrow_mut().iter_mut() {
            if veil.shows_frame() && !crate::last_frames::has(*tab) {
                veil.drop_frame();
            }
        }
    });
}

/// The loaded tab came to the front, in `view`. Covers it with its last frame,
/// if one was kept, until its page draws again: Chromium may have dropped the
/// tab's own frame on the GPU, which would show nothing until then.
pub(crate) fn cover_shown(tab: TabId) {
    let Some(view) = view_of(tab) else {
        return;
    };
    let Some(jpeg) = crate::last_frames::take(tab) else {
        return;
    };
    let mtm = view.mtm();
    let id = next_id();
    start_timers(tab, id);
    let veil = Veil {
        veil: PageVeil::cover_with_frame(mtm, &view, &jpeg, move || reveal(tab)),
        id,
        // The page is there under it: giving way shows it.
        committed: true,
        cover: Cover::New,
    };
    let old = VEILS.with(|v| v.borrow_mut().insert(tab, veil));
    drop(old);
}

/// The tab started opening `url` afresh. Covers it with the page's picture,
/// if one fits, until the new page paints. A picture left from an older
/// navigation gives way, since it shows another page. A last frame on a
/// browser loading again stays.
pub(crate) fn navigating(tab: TabId, url: &str) {
    tracing::debug!(%tab, "page opening afresh");
    let current = VEILS.with(|v| {
        v.borrow()
            .get(&tab)
            .map(|veil| (veil.veil.shows_frame(), veil.cover.clone()))
    });
    match &current {
        Some((true, Cover::New)) => return,
        Some((true, Cover::Seen { url: shown, .. })) if shown == url => return,
        _ => {}
    }
    let Some((image, view)) = crate::picture_book::cover_for(tab, url) else {
        if matches!(current, Some((true, Cover::Seen { .. }))) {
            reveal(tab);
        }
        crate::chrome::served::uncovered(tab);
        return;
    };
    show_seen(tab, url, &image, &view, current.map(|(_, cover)| cover));
}

/// The tab steps back or forward to `url`, which shows as `image` in `view`:
/// its ghost (see [`crate::ghost_history`]). Covers it until the page paints,
/// over the page being left, as a picture of a page opened afresh does.
pub(crate) fn stepping(tab: TabId, url: &str, image: &NSImage, view: &NSView) {
    let current = VEILS.with(|v| v.borrow().get(&tab).map(|veil| veil.cover.clone()));
    if current == Some(Cover::New) && shows_frame(tab) {
        return;
    }
    show_seen(tab, url, image, view, current);
}

/// Covers the tab with `image`, the picture of `url`, in place of `current`.
fn show_seen(tab: TabId, url: &str, image: &NSImage, view: &NSView, current: Option<Cover>) {
    let id = next_id();
    start_timers(tab, id);
    crate::chrome::served::covered(tab);
    let veil = PageVeil::cover_with_image(view.mtm(), view, image, move || reveal(tab));
    // A page on screen stays under the picture until the new one commits. A
    // browser yet to show a page keeps the sheet under it.
    let over_live = current.is_none_or(|cover| {
        matches!(
            cover,
            Cover::Seen {
                over_live: true,
                ..
            }
        )
    });
    let veil = Veil {
        veil,
        id,
        committed: false,
        cover: Cover::Seen {
            url: url.to_owned(),
            over_live,
        },
    };
    tracing::debug!(%tab, over_live, "picture shown");
    let old = VEILS.with(|v| v.borrow_mut().insert(tab, veil));
    drop(old);
}

/// True when the tab's veil shows its last frame.
fn shows_frame(tab: TabId) -> bool {
    VEILS.with(|v| {
        v.borrow()
            .get(&tab)
            .is_some_and(|veil| veil.veil.shows_frame())
    })
}

/// A timer on the veil `id` fired: the live page is late, so the frame takes
/// `look`.
fn timed(tab: TabId, id: u64, look: Look) {
    let current = VEILS.with(|v| v.borrow().get(&tab).is_some_and(|veil| veil.id == id));
    if !current || !shows_frame(tab) {
        return;
    }
    match look {
        Look::Fresh => {}
        Look::Stale => VEILS.with(|v| {
            if let Some(veil) = v.borrow().get(&tab) {
                veil.veil.dim();
            }
        }),
        Look::Gone => {
            tracing::debug!(%tab, "last frame gave way: the page is late");
            reveal(tab);
        }
    }
}

/// The frame gives way to what is really there: the page if it committed, the
/// page being left under a seen frame, or the sheet until a page commits.
fn reveal(tab: TabId) {
    let showing = VEILS.with(|v| {
        let mut veils = v.borrow_mut();
        let veil = veils.get_mut(&tab)?;
        let over_live = matches!(
            veil.cover,
            Cover::Seen {
                over_live: true,
                ..
            }
        );
        if !over_live {
            veil.veil.drop_frame();
        }
        Some(veil.committed || over_live)
    });
    if showing == Some(true) {
        lift(tab);
    }
}

/// A history step came from the back/forward cache, so the page is on show
/// already. A ghost over it (see [`crate::ghost_history`]) gives way.
pub(crate) fn restored(tab: TabId) {
    let seen = VEILS.with(|v| {
        v.borrow()
            .get(&tab)
            .is_some_and(|veil| matches!(veil.cover, Cover::Seen { .. }))
    });
    if seen {
        lift(tab);
    }
}

/// The human pressed a key or a button in the tab's page. A frame over it
/// gives way at once, so nothing more is aimed at a picture.
pub(crate) fn touched(tab: TabId) {
    if shows_frame(tab) {
        reveal(tab);
    }
}

/// The tab's browser arrived and added its own view. Keep the veil above it.
pub(crate) fn browser_arrived(tab: TabId) {
    VEILS.with(|v| {
        if let Some(veil) = v.borrow().get(&tab) {
            veil.veil.raise();
        }
    });
}

/// A document committed in the tab. A real page lifts the veil, unless it shows
/// the last frame: that waits for the first paint.
pub(crate) fn load_started(tab: TabId, url: &str) {
    if is_blank(url) {
        return;
    }
    if !shows_frame(tab) {
        lift(tab);
        return;
    }
    VEILS.with(|v| {
        if let Some(veil) = v.borrow_mut().get_mut(&tab) {
            veil.committed = true;
        }
    });
}

/// The tab's page first painted, or finished loading. Lifts any veil.
pub(crate) fn painted(tab: TabId) {
    lift(tab);
}

/// The tab's page finished loading. Lifts a veil showing the last frame, in
/// case the page never painted.
pub(crate) fn loaded(tab: TabId) {
    if shows_frame(tab) {
        lift(tab);
    }
}

/// Lifts the tab's veil, if it has one. A failed load does this too, since its
/// problem page covers the tab on its own.
pub(crate) fn lift(tab: TabId) {
    let veil = VEILS.with(|v| v.borrow_mut().remove(&tab));
    if let Some(veil) = veil {
        veil.veil.lift();
    }
}

/// Forgets a closed tab and removes its veil at once.
pub(crate) fn detach(tab: TabId) {
    VIEWS.with(|v| v.borrow_mut().remove(&tab));
    let gone = VEILS.with(|v| v.borrow_mut().remove(&tab));
    drop(gone);
    stop_resting(tab);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_blank_urls_keep_the_veil() {
        assert!(is_blank(""));
        assert!(is_blank("about:blank"));
        assert!(!is_blank("https://www.youtube.com/"));
        assert!(!is_blank("about:blank#x"));
    }
}
