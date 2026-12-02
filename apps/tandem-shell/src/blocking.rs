//! Ad and tracker blocking: the filter the engine asks, the global switch, and each
//! site's override.
//!
//! The engine asks [`Filter`] about every subresource request and every document a
//! frame starts, in the human's tabs and the agents' alike. Blocking is on for a page
//! when its top page's site says so, else when the global switch is on
//! (`tandem_adblock::blocking_on`). Overrides live in the profile's site permissions
//! as [`SitePermission::Ads`]. A private window keeps its own in memory, over the saved
//! ones, and forgets them when private browsing ends. Agents can change neither.
//! See ADR 0048.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tandem_core::SitePermission;
use tandem_engine_cef::filter::{FilteredRequest, RequestFilter, set_request_filter};
use tandem_session::{SitePermissions, origin_of};

/// The global switch, `settings.blocking.ads_and_trackers`.
static GLOBAL: AtomicBool = AtomicBool::new(true);

/// Overrides set in private windows, by origin: true when blocking is on. Never saved.
static PRIVATE: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// The private windows' override for `origin`, if they set one.
fn private_override(origin: &str) -> Option<bool> {
    let private = PRIVATE.lock().unwrap_or_else(PoisonError::into_inner);
    private.as_ref()?.get(origin).copied()
}

/// The profile's saved overrides, shared with page prompts.
fn saved() -> Arc<SitePermissions> {
    crate::prompts::store()
}

/// True when pages whose top page is `page_url` block ads and trackers.
fn on_for(page_url: &str, private: bool) -> bool {
    let global = GLOBAL.load(Ordering::Relaxed);
    let Some(origin) = origin_of(page_url) else {
        return global;
    };
    if let Some(on) = private.then(|| private_override(&origin)).flatten() {
        return on;
    }
    tandem_adblock::blocking_on(global, saved().get(&origin, SitePermission::Ads))
}

/// What the engine asks.
struct Filter;

impl RequestFilter for Filter {
    fn blocks(&self, request: &FilteredRequest<'_>) -> bool {
        let Some(blocker) = tandem_adblock::shared() else {
            return false;
        };
        on_for(request.page_url, request.private)
            && blocker.blocks(request.url, request.kind, request.method, request.page_url)
    }

    fn hiding_css(&self, frame_url: &str, page_url: &str, private: bool) -> Option<String> {
        let blocker = tandem_adblock::shared()?;
        on_for(page_url, private)
            .then(|| blocker.hiding_css(frame_url))
            .flatten()
    }
}

/// Sets the engine's filter. Call before the first tab. Requests go through until
/// [`apply`] starts the lists loading.
pub(crate) fn install() {
    set_request_filter(Filter);
}

/// Applies the global switch, and starts loading the lists if they are not yet.
/// Call once the first window shows, and after each settings change.
pub(crate) fn apply(settings: tandem_settings::BlockingSettings) {
    GLOBAL.store(settings.ads_and_trackers, Ordering::Relaxed);
    // Loaded even when the switch is off: a site may turn blocking on for itself.
    tandem_adblock::load_in_background();
}

/// Whether blocking is on for the site at `url`, or `None` for a page that is not on
/// a web site, such as a new tab page.
pub(crate) fn site_blocking(url: &str, private: bool) -> Option<bool> {
    let web = url.starts_with("http://") || url.starts_with("https://");
    (web && origin_of(url).is_some()).then(|| on_for(url, private))
}

/// Turns blocking on or off for the site at `url`, as the human asked from the tab
/// menu or the command bar. A private window keeps it in memory only.
pub(crate) fn set_site_blocking(url: &str, private: bool, on: bool) {
    let Some(origin) = origin_of(url) else {
        return;
    };
    tracing::info!(on, private, "site blocking changed");
    if private {
        let mut overrides = PRIVATE.lock().unwrap_or_else(PoisonError::into_inner);
        overrides.get_or_insert_default().insert(origin, on);
        return;
    }
    let saved = saved();
    let result = match tandem_adblock::override_for(GLOBAL.load(Ordering::Relaxed), on) {
        Some(decision) => saved.set(&origin, [(SitePermission::Ads, decision)]),
        None => saved.remove(&origin, SitePermission::Ads),
    };
    if let Err(error) = result {
        tracing::warn!(%error, "site blocking not saved");
    }
}

/// Private browsing ended: forget its overrides.
pub(crate) fn private_session_ended() {
    *PRIVATE.lock().unwrap_or_else(PoisonError::into_inner) = None;
}
