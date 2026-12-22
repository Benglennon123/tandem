//! Settings, the settings page, and links handed over by other apps.
//!
//! Loads `<profile>/settings.json`, applies it to the chrome, and keeps the settings
//! page around for Cmd+Comma. It shows in the window the human used last. Installs
//! the app delegate, so links from other apps open once tandem is the default
//! browser: in the space a link rule names, else in a quick window or as tabs, as the
//! links setting says.

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::MainThreadMarker;
use tandem_settings::{
    AppearanceSettings, LinkSettings, PanelSettings, SearchSettings, SettingsStore,
};
use tandem_ui_mac::mac::{
    AppHooks, BrowserChrome, SettingsUi, apply_shortcuts, apply_theme, install_app_delegate,
    on_update_ready, rebuild_menu_bar, set_automatic_updates, start_updater,
};
use tandem_ui_mac::model::{Appearance, UnloadPolicy};

use crate::chrome::with_every_window;

thread_local! {
    /// Settings and the welcome. Built once, shown on demand.
    static SETTINGS: RefCell<Option<SettingsUi>> = const { RefCell::new(None) };
    /// Where links from other apps open, as the settings say now.
    static OTHER_APP_LINKS: RefCell<LinkSettings> = RefCell::default();
}

/// Sets when idle tabs unload and stale tabs archive, and whether a video floats
/// when you leave its tab, in every window open now and later.
fn apply_tabs(tabs: tandem_settings::TabSettings) {
    let mut policy = UnloadPolicy::after(tabs.unload_after());
    // `TANDEM_ONE_LIVE_PAGE`: quiet hidden tabs unload after 120 s.
    if tandem_core::flags::ONE_LIVE_PAGE.is_on() {
        policy.soon = Some(tandem_ui_mac::model::unload::SOON_AFTER);
    }
    policy.away = away_after(tandem_core::flags::AWAY_UNLOAD_MINUTES.value().as_deref());
    // A front page unloaded while away needs its frame for as long as its wait asks.
    crate::last_frames::set_unload_after(tabs.unload_after().max(policy.away));
    let policy = crate::chrome::bench_day::policy(policy);
    let archive = tabs.auto_archive.after();
    let keep_closed = tabs.keep_closed.after();
    let auto_pip = tabs.auto_picture_in_picture;
    with_every_window(move |chrome| {
        chrome.set_unload_policy(policy);
        chrome.set_archive_after(archive);
        chrome.set_keep_closed(keep_closed);
        chrome.set_auto_pip(auto_pip);
    });
}

/// Reads `TANDEM_AWAY_UNLOAD_MINUTES`: minutes away before the front page unloads.
/// Unset, 0 or anything unreadable means never.
fn away_after(value: Option<&str>) -> Option<std::time::Duration> {
    let minutes: f64 = value?.trim().parse().ok()?;
    std::time::Duration::try_from_secs_f64(minutes * 60.0)
        .ok()
        .filter(|after| !after.is_zero())
}

/// Applies the theme to the app and the accent and agent activity to every window.
fn apply_appearance(appearance: AppearanceSettings) {
    apply_theme(appearance.theme.dark());
    let appearance = Appearance::from(appearance);
    with_every_window(move |chrome| chrome.set_appearance(appearance));
}

/// Sends the web panels to every window open now and later. They show only
/// with `TANDEM_WEB_PANELS=1`, while they are a prototype.
fn apply_panels(panels: &PanelSettings) {
    let mut panels = panels.clone();
    panels.enabled = tandem_settings::panels_enabled_by_env();
    with_every_window(move |chrome| chrome.set_web_panels(panels.clone()));
}

/// Loads settings, applies them, and installs the settings page and app delegate.
/// Call on the main thread once the chrome is open.
pub(crate) fn install(mtm: MainThreadMarker) {
    let profile = tandem_core::paths::default_profile_dir();
    let store = SettingsStore::open(&profile);
    tracing::info!(path = %store.path().display(), "settings");
    apply_search(&store.get().search);
    apply_tabs(store.get().tabs);
    apply_appearance(store.get().appearance);
    apply_panels(&store.get().panels);
    crate::replay::apply(store.get().replay.frames);
    crate::agent_center::set_keep(store.get().agents.keep_history);
    OTHER_APP_LINKS.with(|l| l.replace(store.get().links.clone()));
    // The menu bar is in by now. Moved shortcuts build it again.
    apply_shortcuts(mtm, &store.get().shortcuts);
    crate::blocking::apply(store.get().blocking);
    crate::chrome::start_unloader();
    // Release builds carry Sparkle. Dev builds log that updates are off.
    // Once an update is staged, every window, the menu and settings say so.
    on_update_ready(move |version| {
        crate::chrome::each_window(|chrome: &BrowserChrome| chrome.update_ready(version));
        rebuild_menu_bar(mtm);
        SETTINGS.with(|s| {
            if let Some(window) = s.borrow().as_ref() {
                window.refresh();
            }
        });
    });
    start_updater(mtm, store.get().updates.automatic);

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let window = SettingsUi::new(mtm, store, home, profile, move |settings| {
        crate::telemetry::settings_changed(settings);
        apply_search(&settings.search);
        apply_tabs(settings.tabs);
        apply_appearance(settings.appearance);
        apply_panels(&settings.panels);
        crate::replay::apply(settings.replay.frames);
        crate::agent_center::set_keep(settings.agents.keep_history);
        OTHER_APP_LINKS.with(|l| l.replace(settings.links.clone()));
        crate::blocking::apply(settings.blocking);
        set_automatic_updates(settings.updates.automatic);
        apply_shortcuts(mtm, &settings.shortcuts);
    });
    window.set_import_hook(crate::imports::apply_import);
    window.set_open_hook(|url| crate::chrome::open_urls(&[url.to_owned()]));
    window.set_spaces_hook(crate::chrome::link_spaces);
    window.set_agent_setup(crate::agents::connect_setup());
    // No hook, no import rows. See `tandem_engine_cef::passwords::enabled`.
    if tandem_engine_cef::passwords::enabled() {
        window.set_passwords_hook(crate::passwords::import);
        tandem_ui_mac::mac::set_logins(std::sync::Arc::new(crate::login_book::open));
    }
    if window.welcome_pending() {
        resume_welcome(&window);
    }
    SETTINGS.with(|s| *s.borrow_mut() = Some(window));
    // A window changed the web panels: keep them. Saving applies them to every
    // window again, which changes nothing in the one that changed them.
    crate::chrome::on_panels_changed(|panels| {
        SETTINGS.with(|s| {
            if let Some(window) = s.borrow().as_ref() {
                window.update(|settings| settings.panels = panels);
            }
        });
    });

    // A quick window made a link rule: keep it, and show it if settings are open.
    crate::chrome::on_link_rule(|site, space| {
        SETTINGS.with(|s| {
            if let Some(window) = s.borrow().as_ref() {
                window.update(|settings| settings.links.rules.set(site, space));
                window.refresh();
            }
        });
    });

    install_app_delegate(
        mtm,
        AppHooks {
            open_urls: Box::new(|urls| {
                let links = OTHER_APP_LINKS.with(|l| l.borrow().clone());
                crate::chrome::open_links_from_apps(&urls, &links);
            }),
            show_settings: Box::new(|| {
                SETTINGS.with(|s| {
                    if let Some(window) = s.borrow().as_ref() {
                        show_settings(window);
                    }
                });
            }),
            show_agents: Box::new(crate::agent_center::show),
            in_front: Box::new(crate::chrome::app_in_front),
        },
    );
}

/// Shows the welcome at launch, on the step it was left on if tandem quit while
/// it was open. Allowing screen recording makes macOS restart tandem.
fn resume_welcome(window: &SettingsUi) {
    match crate::chrome::welcome_host() {
        Some(host) => window.resume_welcome(host),
        None => tracing::warn!("no normal window for the welcome"),
    }
}

/// Shows settings over the window the human used last, opening one if none is.
fn show_settings(window: &SettingsUi) {
    match crate::chrome::settings_host() {
        Some(host) => window.show(host),
        None => tracing::warn!("no window for settings"),
    }
}

/// Shows settings on `pane`, over the window the human used last.
pub(crate) fn show_pane(pane: tandem_ui_mac::model::settings_page::SettingsPane) {
    let host = crate::chrome::settings_host();
    SETTINGS.with(|s| match (s.borrow().as_ref(), host) {
        (Some(window), Some(host)) => window.show_pane(host, pane),
        _ => tracing::warn!("no window for settings"),
    });
}

/// Reads the settings pane showing again, after a change made elsewhere.
pub(crate) fn refresh() {
    SETTINGS.with(|s| {
        if let Some(window) = s.borrow().as_ref() {
            window.refresh();
        }
    });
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
