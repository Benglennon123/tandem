//! The page's tailors menu, from the page's context menu or the command bar: each
//! tailor on the site with its switch, the site's own switch, reloading without
//! tailors, and the Tailors pane of settings. Its rows and words are
//! [`tandem_ui_mac::model::tailors::page_menu`]. See ADR 0051. Runs on the main thread,
//! posted there so the menu never pops inside a CEF callback or the chrome's state.

use tandem_core::TabId;
use tandem_tailors::{SitePattern, TailorStore};
use tandem_ui_mac::mac::{MenuLine, pop_up_at_pointer};
use tandem_ui_mac::model::settings_page::SettingsPane;
use tandem_ui_mac::model::tailors::{MenuAction, MenuRow, page_menu};

/// Pops the tailors menu for `tab`'s page at the pointer, and does what was picked.
pub(crate) fn show(tab: TabId) {
    let (Some(store), Some(browser)) =
        (crate::tailors::store(), crate::tailor_review::browser(tab))
    else {
        return;
    };
    let url = browser.url().unwrap_or_default();
    let Some(site) = SitePattern::host_of(&url) else {
        tracing::debug!(%tab, "no site to tailor on this page");
        return;
    };
    let on_page = crate::tailor_review::tailors_on(&url);
    let site_off = store.active_set().is_off(&url);
    let rows = page_menu(&on_page, &site, site_off);
    let lines: Vec<MenuLine> = rows.iter().map(line).collect();
    let picked = pop_up_at_pointer(&lines).and_then(|i| rows.get(i));
    let Some(MenuRow::Item {
        action: Some(action),
        ..
    }) = picked
    else {
        return;
    };
    tracing::info!(%tab, ?action, "tailors menu");
    match action {
        MenuAction::Toggle { id, on } => {
            if let Err(error) = store.set_on(id, *on) {
                tracing::warn!(%error, "could not turn a tailor on or off");
            }
        }
        MenuAction::Review(id) => crate::tailor_review::review(tab, id),
        MenuAction::SiteOff(off) => set_site_off(&store, &site, &url, *off),
        MenuAction::ReloadWithout => browser.reload_without_tailors(),
        MenuAction::Settings => crate::settings::show_pane(SettingsPane::Tailors),
    }
}

fn line(row: &MenuRow) -> MenuLine {
    match row {
        MenuRow::Item {
            title,
            checked,
            action,
        } => MenuLine::Choice {
            title: title.clone(),
            checked: *checked,
            enabled: action.is_some(),
        },
        MenuRow::Separator => MenuLine::Separator,
    }
}

/// Turns tailors off for `site`, or back on for `url`. Back on clears every pattern
/// that holds the page, such as a `*.domain` turned off from the CLI.
fn set_site_off(store: &TailorStore, site: &SitePattern, url: &str, off: bool) {
    let result = if off {
        store.set_site_off(site, true)
    } else {
        store.sites_off().and_then(|patterns| {
            patterns
                .iter()
                .filter(|p| p.matches(url))
                .try_for_each(|p| store.set_site_off(p, false))
        })
    };
    if let Err(error) = result {
        tracing::warn!(%error, "could not change the site's tailors");
    }
}
