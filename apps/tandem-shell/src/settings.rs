//! Settings, the settings window, and links handed over by other apps.
//!
//! Loads `<profile>/settings.json`, applies it to the chrome, and keeps the settings
//! window around for Cmd+Comma. Installs the app delegate, so links from other apps
//! open as tabs once tandem is the default browser.

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::MainThreadMarker;
use tandem_settings::{AppearanceSettings, SearchSettings, SettingsStore};
use tandem_ui_mac::mac::{
    AppHooks, SettingsWindow, WelcomeHooks, apply_theme, install_app_delegate,
};
use tandem_ui_mac::model::{Appearance, UnloadPolicy};

use crate::chrome::with_every_window;

thread_local! {
    /// The settings window. Built once, shown on demand.
    static SETTINGS: RefCell<Option<SettingsWindow>> = const { RefCell::new(None) };
}

/// Sets when idle tabs unload and stale tabs archive, in every window open now
/// and later.
fn apply_unload(tabs: tandem_settings::TabSettings) {
    let policy = UnloadPolicy {
        after: tabs.unload_after(),
    };
    let archive = tabs.auto_archive.after();
    with_every_window(move |chrome| {
        chrome.set_unload_policy(policy);
        chrome.set_archive_after(archive);
    });
}

/// Applies the theme to the app and the accent and agent activity to every window.
fn apply_appearance(appearance: AppearanceSettings) {
    apply_theme(appearance.theme.dark());
    let appearance = Appearance::from(appearance);
    with_every_window(move |chrome| chrome.set_appearance(appearance));
}

/// Loads settings, applies them, and installs the settings window and app delegate.
/// Call on the main thread once the chrome is open.
pub(crate) fn install(mtm: MainThreadMarker) {
    let profile = tandem_core::paths::default_profile_dir();
    let store = SettingsStore::open(&profile);
    tracing::info!(path = %store.path().display(), "settings");
    apply_search(&store.get().search);
    apply_unload(store.get().tabs);
    apply_appearance(store.get().appearance);
    crate::chrome::start_unloader();

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let window = SettingsWindow::new(mtm, store, home, profile, |settings| {
        apply_search(&settings.search);
        apply_unload(settings.tabs);
        apply_appearance(settings.appearance);
    });
    window.set_import_hook(crate::imports::apply_import);
    if !window.welcome_shown() {
        window.show_welcome(welcome_hooks());
    }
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
            show_welcome: Box::new(|| {
                SETTINGS.with(|s| {
                    if let Some(window) = s.borrow().as_ref() {
                        window.show_welcome(welcome_hooks());
                    }
                });
            }),
        },
    );
}

/// What the welcome needs from the app: the Essentials of the window in use.
fn welcome_hooks() -> WelcomeHooks {
    WelcomeHooks {
        essentials: Box::new(crate::chrome::essential_urls),
        add_essentials: Box::new(|pages| crate::chrome::add_essentials(&pages)),
    }
}

/// Sends the search settings to every window's command bar.
fn apply_search(search: &SearchSettings) {
    let engine = search.engine.clone();
    let suggestions = search.suggestions;
    with_every_window(move |chrome| {
        chrome.set_search_engine(engine.clone());
        chrome.set_search_suggestions(suggestions);
    });
}
