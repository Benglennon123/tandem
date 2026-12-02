//! Tailors in the app: one store per profile, shared by the broker and the chrome, and
//! handed to the engine on every change. On only with `TANDEM_TAILORS=1` for now. See
//! `docs/adr/0050-tailors-fit-a-site-to-you.md`.
//!
//! `tandem-mcp tailors` changes the same files from another process, so a background
//! thread looks at the folder every few seconds and sends the set again when it moved.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use tandem_tailors::{TailorSet, TailorStore};

/// How often the folder is checked for changes made outside the app.
const WATCH_EVERY: Duration = Duration::from_secs(3);

/// The profile's tailors, when they are on.
pub(crate) fn store() -> Option<Arc<TailorStore>> {
    static STORE: OnceLock<Option<Arc<TailorStore>>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            if !tandem_tailors::enabled_by_env() {
                return None;
            }
            let store = TailorStore::open(&tandem_core::paths::default_profile_dir());
            tracing::info!(dir = %store.dir().display(), "tailors on");
            Some(Arc::new(store))
        })
        .clone()
}

/// Sends the set to the engine and tells the chrome what changed.
fn apply(set: TailorSet) {
    tandem_engine_cef::tailors::set(set);
    tandem_engine_cef::embed::post_to_ui(crate::chrome::tailors_changed);
}

/// Hands the engine the set before any page is made, and keeps it current. Call once
/// at startup on the main thread, before the first window opens.
pub(crate) fn start() {
    let Some(store) = store() else { return };
    tandem_ui_mac::model::tailors::set_enabled(true);
    tandem_ui_mac::mac::set_tailor_store(Arc::clone(&store));
    store.set_listener(Arc::new(apply));
    tandem_engine_cef::tailors::set(store.active_set());
    let spawned = std::thread::Builder::new()
        .name("tandem-tailors-watch".to_owned())
        .spawn(move || watch(&store));
    if let Err(error) = spawned {
        tracing::warn!(%error, "changes from tandem-mcp tailors apply after a restart");
    }
}

/// The newest change time in the folder: its own, for files added or removed, and each
/// file's, for one rewritten in place.
fn changed_at(store: &TailorStore) -> Option<SystemTime> {
    let dir = std::fs::read_dir(store.dir()).ok()?;
    let own = std::fs::metadata(store.dir())
        .and_then(|m| m.modified())
        .ok();
    dir.flatten()
        .filter_map(|e| e.metadata().and_then(|m| m.modified()).ok())
        .chain(own)
        .max()
}

fn watch(store: &TailorStore) {
    let mut seen = changed_at(store);
    loop {
        std::thread::sleep(WATCH_EVERY);
        let now = changed_at(store);
        if now != seen {
            seen = now;
            store.touch();
        }
    }
}
