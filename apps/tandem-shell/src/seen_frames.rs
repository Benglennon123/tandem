//! Seen frames: a page opened again shows as it looked on an earlier visit, at
//! once, until the live page paints. Behind `TANDEM_SEEN_FRAMES`.
//!
//! A page shown in a human tab is captured a moment after it finishes loading,
//! if it is still at its top, and when its tab leaves the screen at its top. The
//! frame is kept by profile and address. When a tab later opens that address
//! afresh, by a link, the command bar or a bookmark, its veil shows the frame
//! (see [`crate::veils`]). The rules for what is kept, where it may show and when
//! it goes are in [`tandem_ui_mac::model::seen_frame`]. Frames live in memory
//! only, never for a private window. Everything here runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use tandem_core::flags::SEEN_FRAMES;
use tandem_core::{SessionId, TabId};
use tandem_engine_cef::embed::{BrowserHandle, PageFrame, post_to_ui_after};
use tandem_ui_mac::mac::appears_dark;
use tandem_ui_mac::model::seen_frame::{Place, Seen, SeenFrames};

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
    static FRAMES: RefCell<SeenFrames<Option<SessionId>>> = RefCell::new(SeenFrames::default());
    static TABS: RefCell<HashMap<TabId, Bound>> = RefCell::new(HashMap::new());
}

/// True when seen frames are on.
pub(crate) fn on() -> bool {
    ON.with(|on| {
        let value = on.get().unwrap_or_else(|| SEEN_FRAMES.is_on());
        on.set(Some(value));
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

/// Where a frame for the tab would show now, and its profile.
fn place_of(tab: TabId) -> Option<(Option<SessionId>, Place)> {
    TABS.with(|t| {
        let tabs = t.borrow();
        let bound = tabs.get(&tab)?;
        let size = bound.view.bounds().size;
        let place = Place {
            width: size.width,
            height: size.height,
            dark: appears_dark(&bound.view),
        };
        Some((bound.profile, place))
    })
}

/// Keeps `frame`, taken from the tab, if it shows its page's top.
pub(crate) fn taken(tab: TabId, frame: &PageFrame) {
    if !frame.at_top {
        return;
    }
    let Some((profile, place)) = place_of(tab) else {
        return;
    };
    let seen = Seen {
        jpeg: frame.jpeg.clone(),
        width: place.width,
        height: place.height,
        dark: place.dark,
    };
    let kb = seen.jpeg.len() >> 10;
    let (kept, total_kb) = FRAMES.with(|f| {
        let mut frames = f.borrow_mut();
        frames.keep(&profile, &frame.url, seen, Instant::now());
        (frames.len(), frames.bytes() >> 10)
    });
    tracing::debug!(
        %tab,
        kb,
        kept,
        total_kb,
        width = place.width,
        height = place.height,
        dark = place.dark,
        "seen frame kept"
    );
}

/// The tab's page finished loading. Captures it a moment later if it is still
/// shown, on the same load, and has no fresh frame.
pub(crate) fn loaded(tab: TabId) {
    let load = TABS.with(|t| {
        let mut tabs = t.borrow_mut();
        let bound = tabs.get_mut(&tab)?;
        bound.load += 1;
        Some(bound.load)
    });
    let Some(load) = load else { return };
    tracing::debug!(%tab, load, "seen frame capture planned");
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
        tracing::debug!(%tab, "seen frame not captured: hidden or loading again");
        return;
    };
    let Some(url) = handle.url() else { return };
    if !FRAMES.with(|f| f.borrow().wants(&profile, &url, Instant::now())) {
        return;
    }
    handle.capture_at_top(move |frame| match frame {
        Some(frame) => taken(tab, &frame),
        None => tracing::debug!(%tab, "seen frame not captured: refused or scrolled"),
    });
}

/// The frame to show while the tab opens `url` afresh, if one fits, and the
/// view it covers.
pub(crate) fn frame_for(tab: TabId, url: &str) -> Option<(Vec<u8>, Retained<NSView>)> {
    if !on() {
        return None;
    }
    let (profile, place) = place_of(tab)?;
    let jpeg = FRAMES.with(|f| {
        f.borrow()
            .find(&profile, url, place, Instant::now())
            .map(|seen| seen.jpeg.clone())
    });
    let Some(jpeg) = jpeg else {
        tracing::debug!(
            %tab,
            width = place.width,
            height = place.height,
            dark = place.dark,
            "no seen frame fits"
        );
        return None;
    };
    let view = TABS.with(|t| t.borrow().get(&tab).map(|bound| bound.view.clone()))?;
    Some((jpeg, view))
}

/// A page committed `url`. A sign-out drops its site's frames.
pub(crate) fn navigated(url: &str) {
    let gone = FRAMES.with(|f| f.borrow_mut().navigated(url));
    if gone > 0 {
        tracing::debug!(gone, "seen frames dropped at a sign-out");
    }
}

/// Drops every frame, for `why`: history was cleared, or memory is short.
pub(crate) fn forget_all(why: &'static str) {
    let kept = FRAMES.with(|f| {
        let mut frames = f.borrow_mut();
        let kept = frames.len();
        frames.forget_all();
        kept
    });
    if kept > 0 {
        tracing::debug!(kept, why, "seen frames dropped");
    }
}

/// Drops frames too old to show. Called once a minute.
pub(crate) fn expire() {
    FRAMES.with(|f| {
        let mut frames = f.borrow_mut();
        if !frames.is_empty() {
            frames.expire(Instant::now());
        }
    });
}
