//! Sample data for the Settings screenshots.

use anyhow::Context as _;
use objc2::MainThreadMarker;
use tandem_ui_mac::mac::BrowserChrome;

// Settings on the shortcuts pane, on a settings file of its own with keys
// moved: Duplicate Tab took ⌘D from Pin, Rename Space has ⌃⇧R, Print has ⌥⌘P.
pub(super) fn shortcuts(
    mtm: MainThreadMarker,
    chrome: &BrowserChrome,
) -> anyhow::Result<tandem_ui_mac::mac::SettingsUi> {
    use tandem_ui_mac::mac::{SettingsUi, apply_shortcuts};
    use tandem_ui_mac::model::settings_page::SettingsPane;

    let dir = std::env::temp_dir().join("tandem-shortcuts-demo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).context("could not make the demo profile")?;
    let mut store = tandem_settings::SettingsStore::open(&dir);
    store
        .update(|s| {
            let o = &mut s.shortcuts.overrides;
            o.insert("duplicate_tab".into(), Some("cmd+d".into()));
            o.insert("toggle_pin".into(), None);
            o.insert("rename_space".into(), Some("ctrl+shift+r".into()));
            o.insert("print".into(), Some("cmd+option+p".into()));
        })
        .context("could not write the demo settings")?;
    apply_shortcuts(mtm, &store.get().shortcuts);
    let ui = SettingsUi::new(mtm, store, dir.clone(), dir, move |s| {
        apply_shortcuts(mtm, &s.shortcuts);
    });
    ui.show_pane(chrome.cover_host(), SettingsPane::Shortcuts);
    Ok(ui)
}

// Settings on the About pane, on an empty settings file of its own. Outside an app
// bundle there are no licenses, so their button shows off.
pub(super) fn updates(
    mtm: MainThreadMarker,
    chrome: &BrowserChrome,
) -> anyhow::Result<tandem_ui_mac::mac::SettingsUi> {
    use tandem_ui_mac::mac::SettingsUi;
    use tandem_ui_mac::model::settings_page::SettingsPane;

    let dir = std::env::temp_dir().join("tandem-updates-demo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).context("could not make the demo profile")?;
    let store = tandem_settings::SettingsStore::open(&dir);
    let ui = SettingsUi::new(mtm, store, dir.clone(), dir, |_| {});
    ui.show_pane(chrome.cover_host(), SettingsPane::About);
    Ok(ui)
}

// Settings on the General pane with link rules, one of them for a space that is gone.
pub(super) fn link_rules(
    mtm: MainThreadMarker,
    chrome: &BrowserChrome,
) -> anyhow::Result<tandem_ui_mac::mac::SettingsUi> {
    use tandem_settings::LinkSite;
    use tandem_ui_mac::mac::SettingsUi;
    use tandem_ui_mac::model::settings_page::SettingsPane;

    let dir = std::env::temp_dir().join("tandem-link-rules-demo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).context("could not make the demo profile")?;
    let spaces = chrome.link_spaces();
    let gone = tandem_core::SpaceKey::new();
    let key = |i: usize| spaces.get(i).map_or(gone, |s| s.key);
    let rules = [
        ("github.com/work", key(1)),
        ("mail.google.com", key(0)),
        ("example.com", gone),
    ]
    .map(|(site, space)| LinkSite::parse(site).map(|site| (site, space)));
    let mut store = tandem_settings::SettingsStore::open(&dir);
    store
        .update(|s| {
            for (site, space) in rules.into_iter().flatten() {
                s.links.rules.set(site, space);
            }
        })
        .context("could not write the demo settings")?;
    let ui = SettingsUi::new(mtm, store, dir.clone(), dir, |_| {});
    ui.set_spaces_hook(move || spaces.clone());
    ui.show_pane(chrome.cover_host(), SettingsPane::General);
    Ok(ui)
}

// The welcome on one of its steps, on a scratch Mac with Arc, Chrome and Safari and
// some history: `--demo welcome-import`, and `welcome-essentials`, `welcome-agents`
// and `welcome-default_browser`.
pub(super) fn welcome(
    mtm: MainThreadMarker,
    chrome: &BrowserChrome,
    step: &str,
) -> anyhow::Result<tandem_ui_mac::mac::SettingsUi> {
    use tandem_history::{HistoryStore, Visitor};
    use tandem_ui_mac::mac::SettingsUi;

    let dir = std::env::temp_dir().join("tandem-welcome-demo");
    let _ = std::fs::remove_dir_all(&dir);
    for browser in [
        tandem_import::Source::Arc,
        tandem_import::Source::Chrome,
        tandem_import::Source::Safari,
    ] {
        std::fs::create_dir_all(browser.data_dir(&dir)).context("could not make a browser")?;
    }
    let history = HistoryStore::open(&dir).context("could not make the demo history")?;
    let sites = [
        ("https://github.com/", "GitHub"),
        ("https://mail.google.com/", "Gmail"),
        ("https://www.notion.so/", "Notion"),
        ("https://www.youtube.com/", "YouTube"),
        ("https://www.figma.com/", "Figma"),
        ("https://open.spotify.com/", "Spotify"),
        ("https://calendar.google.com/", "Calendar"),
        ("https://news.ycombinator.com/", "Hacker News"),
    ];
    for (i, (url, title)) in sites.iter().enumerate() {
        for _ in i..sites.len() {
            history
                .record_visit(url, title, &Visitor::Human, std::time::SystemTime::now())
                .context("could not write the demo history")?;
        }
    }
    let mut store = tandem_settings::SettingsStore::open(&dir);
    store
        .update(|s| {
            s.welcome.resume = Some(tandem_settings::WelcomeResume { step: step.into() });
        })
        .context("could not write the demo settings")?;
    let setup = crate::connect_demo::setup(&dir)?;
    let ui = SettingsUi::new(mtm, store, dir.clone(), dir, |_| {});
    ui.set_agent_setup(setup);
    ui.resume_welcome(chrome.cover_host());
    Ok(ui)
}

// Settings on any pane by its name, such as `settings-privacy`, on an empty
// settings file of its own.
pub(super) fn pane(
    mtm: MainThreadMarker,
    chrome: &BrowserChrome,
    name: &str,
) -> anyhow::Result<tandem_ui_mac::mac::SettingsUi> {
    use tandem_ui_mac::mac::SettingsUi;
    use tandem_ui_mac::model::settings_page::SettingsPane;

    let pane = SettingsPane::ALL
        .into_iter()
        .find(|p| p.title().to_lowercase().replace(' ', "-") == name)
        .with_context(|| format!("no settings pane named {name}"))?;
    let dir = std::env::temp_dir().join("tandem-settings-demo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).context("could not make the demo profile")?;
    let store = tandem_settings::SettingsStore::open(&dir);
    let ui = SettingsUi::new(mtm, store, dir.clone(), dir, |_| {});
    ui.show_pane(chrome.cover_host(), pane);
    Ok(ui)
}
