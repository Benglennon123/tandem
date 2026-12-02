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

pub(super) fn site_rules(
    mtm: MainThreadMarker,
    chrome: &BrowserChrome,
) -> anyhow::Result<(tandem_ui_mac::mac::SettingsUi, tempfile::TempDir)> {
    use tandem_core::RuleAuthor;
    use tandem_site_rules::{SitePattern, SiteRuleStore};
    use tandem_ui_mac::mac::SettingsUi;
    use tandem_ui_mac::model::settings_page::SettingsPane;

    let profile = tempfile::tempdir()?;
    let dir = profile.path();
    let rules = SiteRuleStore::open(dir)?;
    let site = SitePattern::parse("example.org")?;
    rules.add(&site, "Read pages only", RuleAuthor::Human)?;
    rules.add(
        &site,
        "Export is in the Download menu",
        RuleAuthor::Agent("claude".into()),
    )?;
    let store = tandem_settings::SettingsStore::open(dir);
    let ui = SettingsUi::new(mtm, store, dir.to_owned(), dir.to_owned(), |_| {});
    ui.show_pane(chrome.cover_host(), SettingsPane::Agents);
    Ok((ui, profile))
}
