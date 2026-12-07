//! Where each tab's page was scrolled when it last left the screen.
//!
//! A hidden tab may unload, and an unloaded tab loads its URL again when it is next
//! shown. The new page scrolls back to the place kept here, so unloading costs the
//! human little. Main thread only. See `tandem_engine_cef::place`.

use std::cell::RefCell;
use std::collections::HashMap;

use tandem_core::TabId;
use tandem_engine_cef::place::Place;

thread_local! {
    static PLACES: RefCell<HashMap<TabId, Place>> = RefCell::new(HashMap::new());
}

/// The tab's page answered where it was scrolled. None means at its top.
pub(crate) fn noted(tab: TabId, place: Option<Place>) {
    tracing::debug!(%tab, y = place.as_ref().map(|p| p.y), "page place read");
    PLACES.with(|p| {
        let mut places = p.borrow_mut();
        match place {
            Some(place) => places.insert(tab, place),
            None => places.remove(&tab),
        };
    });
}

/// The tab's page is loading again. Hands over its place, once.
///
/// With `TANDEM_TAB_AHEAD`, a tab loading ahead on hover may unload again
/// unopened, so the place stays. Hiding the tab reads it again.
pub(crate) fn take(tab: TabId) -> Option<Place> {
    let keep = tandem_core::flags::TAB_AHEAD.is_on();
    let place = PLACES.with(|p| {
        let mut places = p.borrow_mut();
        if keep {
            places.get(&tab).cloned()
        } else {
            places.remove(&tab)
        }
    });
    if let Some(place) = &place {
        tracing::debug!(%tab, y = place.y, "page returns to its place");
    }
    place
}

/// The tab closed.
pub(crate) fn forget(tab: TabId) {
    PLACES.with(|p| p.borrow_mut().remove(&tab));
}
