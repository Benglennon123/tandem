//! Veils over new browsers, so a page in dark mode never flashes light.
//!
//! Each browser gets a [`PageVeil`] when it is made. The veil lifts when the
//! first real page commits or fails. A blank tab keeps it, so it shows the page
//! sheet and not Chromium's light canvas. A tab loading again with its last
//! frame (see [`crate::last_frames`]) shows that frame instead, until the page
//! first paints, finishes loading or fails. If the page is late the frame dims,
//! then gives way to the sheet. A press, scroll or key on it gives way at once.
//! The timings are in [`tandem_ui_mac::model::last_frame`]. Everything runs on
//! the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_engine_cef::embed::post_to_ui_after;
use tandem_ui_mac::mac::PageVeil;
use tandem_ui_mac::model::last_frame::{GIVE_UP_AFTER, Look, STALE_AFTER};

/// A tab's veil.
struct Veil {
    veil: PageVeil,
    /// Tells this veil from a later one on the same tab, for timers.
    id: u64,
    /// A real page committed under it.
    committed: bool,
}

thread_local! {
    static VEILS: RefCell<HashMap<TabId, Veil>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// True for a URL that shows nothing: the page sheet should stay.
fn is_blank(url: &str) -> bool {
    url.is_empty() || url == "about:blank"
}

/// Covers `view`, the one the tab's new browser fills, with the tab's last
/// frame if one was kept. Replaces any older veil.
pub(crate) fn cover(tab: TabId, view: &NSView, mtm: MainThreadMarker) {
    let id = NEXT.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    let veil = match crate::last_frames::take(tab) {
        Some(jpeg) => {
            for after in [STALE_AFTER, GIVE_UP_AFTER] {
                post_to_ui_after(after, move || timed(tab, id, Look::after(after)));
            }
            PageVeil::cover_with_frame(mtm, view, &jpeg, move || reveal(tab))
        }
        None => PageVeil::cover(mtm, view),
    };
    let veil = Veil {
        veil,
        id,
        committed: false,
    };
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

/// The frame gives way to what is really there: the page if it committed, or
/// the sheet until it does.
fn reveal(tab: TabId) {
    let committed = VEILS.with(|v| {
        let mut veils = v.borrow_mut();
        let veil = veils.get_mut(&tab)?;
        veil.veil.drop_frame();
        Some(veil.committed)
    });
    if committed == Some(true) {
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
    let gone = VEILS.with(|v| v.borrow_mut().remove(&tab));
    drop(gone);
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
