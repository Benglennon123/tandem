//! Chrome extensions from the Web Store, behind `TANDEM_EXTENSIONS=1`.
//!
//! Before CEF starts, the installed extensions are named for Chromium and the
//! helper that turns them on is loaded. "Add extension to tandem" on a Web Store
//! page downloads the newest version on a thread of its own, and the extension
//! loads after a restart. Updates are checked once per launch, in the background,
//! and also apply after a restart. See ADR 0043 and `tandem-extensions`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use tandem_core::TabId;
use tandem_extensions::{Added, ExtensionId, WebStore};

/// Shown once an extension is downloaded. It loads after a restart.
const RESTART: &str = "Restart to apply";
/// Shown when the newest version is already there.
const ALREADY: &str = "Already added";
/// Shown while one add is still running.
const BUSY: &str = "Still adding the last one";
/// Shown when the add failed. The log says why.
const FAILED: &str = "Could not add extension";

/// True while an add runs, so a second one waits its turn.
static ADDING: AtomicBool = AtomicBool::new(false);

/// Names the installed extensions for Chromium and loads the helper. Call once,
/// before CEF starts. Does nothing unless extensions are on.
pub(crate) fn prepare(cache: &Path) {
    if !tandem_extensions::enabled() {
        return;
    }
    let profile = tandem_core::paths::default_profile_dir();
    match tandem_extensions::prepare(&profile, cache) {
        Ok(helper) => tandem_engine_cef::runtime::load_extensions(vec![helper]),
        Err(error) => tracing::warn!(%error, "extensions will not load this launch"),
    }
}

/// Downloads newer versions of the installed extensions, on a thread of its own.
/// They apply after a restart. Does nothing unless extensions are on.
pub(crate) fn check_updates_in_background() {
    if !tandem_extensions::enabled() {
        return;
    }
    spawn("tandem-extension-updates", || {
        let profile = tandem_core::paths::default_profile_dir();
        let result = store().and_then(|store| tandem_extensions::update_all(&profile, &store));
        match result {
            Ok(updated) if updated.is_empty() => tracing::debug!("extensions are up to date"),
            Ok(updated) => tracing::info!(
                count = updated.len(),
                "extension updates apply after a restart"
            ),
            Err(error) => tracing::warn!(%error, "extension update check failed"),
        }
    });
}

/// Adds the extension whose Web Store page `tab` shows at `url`, then tells the
/// human in that tab's window.
pub(crate) fn add_from_tab(tab: TabId, url: &str) {
    if !tandem_extensions::enabled() {
        return;
    }
    let Some(id) = ExtensionId::from_store_url(url) else {
        tracing::debug!("add extension asked off a store page");
        return;
    };
    if ADDING.swap(true, Ordering::AcqRel) {
        notify(tab, BUSY);
        return;
    }
    spawn("tandem-extension-add", move || {
        let profile = tandem_core::paths::default_profile_dir();
        let result = store().and_then(|store| tandem_extensions::add(&profile, &store, &id));
        ADDING.store(false, Ordering::Release);
        let message = match result {
            Ok(Added::New(version)) => {
                tracing::info!(%id, %version, "extension added, applies after a restart");
                RESTART
            }
            Ok(Added::AlreadyThere(_)) => ALREADY,
            Err(error) => {
                tracing::warn!(%id, %error, "could not add extension");
                FAILED
            }
        };
        notify(tab, message);
    });
}

/// A Web Store client for the running Chromium.
fn store() -> Result<WebStore, tandem_extensions::ExtensionsError> {
    WebStore::new(&tandem_engine_cef::runtime::chromium_version())
}

/// Shows `message` in the window that holds `tab`, from any thread.
fn notify(tab: TabId, message: &'static str) {
    let posted = tandem_engine_cef::embed::post_to_ui(move || {
        crate::chrome::with_tab(tab, |chrome| chrome.show_notice(message));
    });
    if !posted {
        tracing::debug!(message, "no window to tell");
    }
}

/// Runs `job` on a named thread, logging if the thread cannot start.
fn spawn(name: &str, job: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new().name(name.into()).spawn(job) {
        tracing::warn!(%error, thread = name, "could not start an extensions thread");
    }
}
