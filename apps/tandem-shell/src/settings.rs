//! Settings, the settings window, and links handed over by other apps.
//!
//! Loads `<profile>/settings.json`, applies it to the chrome, and keeps the settings
//! window around for Cmd+Comma. Installs the app delegate, so links from other apps
//! open as tabs once tandem is the default browser.

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::MainThreadMarker;
use tandem_settings::SettingsStore;
use tandem_ui_mac::mac::{AppHooks, SettingsWindow, install_app_delegate};
use tandem_ui_mac::model::UnloadPolicy;

use crate::chrome::with_every_window;

thread_local! {
    /// The settings window. Built once, shown on demand.
    static SETTINGS: RefCell<Option<SettingsWindow>> = const { RefCell::new(None) };
}

/// Sets when idle tabs unload, in every window open now and later.
fn apply_unload(tabs: tandem_settings::TabSettings) {
    let policy = UnloadPolicy {
        after: tabs.unload_after(),
    };
    with_every_window(move |chrome| chrome.set_unload_policy(policy));
}

/// Loads settings, applies them, and installs the settings window and app delegate.
/// Call on the main thread once the chrome is open.
pub(crate) fn install(mtm: MainThreadMarker) {
    let profile = tandem_core::paths::default_profile_dir();
    let store = SettingsStore::open(&profile);
    tracing::info!(path = %store.path().display(), "settings");
    let engine = store.get().search.engine.clone();
    with_every_window(move |chrome| chrome.set_search_engine(engine.clone()));
    apply_unload(store.get().tabs);
    crate::chrome::start_unloader();

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let window = SettingsWindow::new(mtm, store, home, profile, |settings| {
        let engine = settings.search.engine.clone();
        with_every_window(move |chrome| chrome.set_search_engine(engine.clone()));
        apply_unload(settings.tabs);
    });
    SETTINGS.with(|s| *s.borrow_mut() = Some(window));

    install_app_delegate(
        mtm,
        AppHooks {
            open_urls: Box::new(|urls| {
                crate::chrome::open_urls(&urls);
            }),
            show_settings: Box::new(|| {
                SETTINGS.with(|s| {
                    if let Some(window) = s.borrow().as_ref() {
                        window.show();
                    }
                });
            }),
        },
    );
}
