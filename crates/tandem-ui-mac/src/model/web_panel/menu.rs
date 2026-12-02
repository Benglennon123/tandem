//! The context menu of a web panel's icon, and which pages can be panels.

use tandem_settings::{PanelMode, WebPanel};

use crate::model::tab_menu::{MenuEntry, TabAction, item};

/// True for a page that can be a web panel: an `http` or `https` page.
#[must_use]
pub fn can_be_panel(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// What the menu needs to know about one panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelState {
    /// Its page is loaded in this window.
    pub loaded: bool,
    /// The human muted it.
    pub muted: bool,
    /// How open panels sit.
    pub mode: PanelMode,
}

/// The menu for one panel's icon. Entries that need a page are greyed out until
/// the panel has one.
#[must_use]
pub fn panel_menu(panel: &WebPanel, state: PanelState) -> Vec<MenuEntry> {
    let PanelState {
        loaded,
        muted,
        mode,
    } = state;
    let mobile = if panel.mobile {
        "Use desktop layout"
    } else {
        "Use phone layout"
    };
    let mute = if muted { "Unmute panel" } else { "Mute panel" };
    let float = match mode {
        PanelMode::Docked => "Float over the page",
        PanelMode::Floating => "Dock beside the page",
    };
    vec![
        item("Reload panel", TabAction::PanelReload, loaded),
        item(mobile, TabAction::PanelMobile, true),
        item(mute, TabAction::PanelMute, loaded),
        item(float, TabAction::PanelMode, true),
        MenuEntry::Separator,
        item("Open in new tab", TabAction::PanelOpenTab, true),
        item("Unload panel", TabAction::PanelUnload, loaded),
        item("Remove panel", TabAction::PanelRemove, true),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menu: &[MenuEntry]) -> Vec<(String, bool)> {
        menu.iter()
            .filter_map(|e| match e {
                MenuEntry::Item { title, enabled, .. } => Some((title.clone(), *enabled)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_web_pages_can_be_panels() {
        assert!(can_be_panel("https://music.test/"));
        assert!(can_be_panel("http://localhost:3000/"));
        assert!(!can_be_panel("about:blank"));
        assert!(!can_be_panel("file:///tmp/a.html"));
        assert!(!can_be_panel(""));
    }

    #[test]
    fn an_unloaded_panel_greys_out_what_needs_its_page() {
        let panel = WebPanel::default();
        let state = PanelState {
            loaded: false,
            muted: false,
            mode: PanelMode::Docked,
        };
        let t = titles(&panel_menu(&panel, state));
        let off: Vec<_> = t
            .iter()
            .filter(|(_, on)| !on)
            .map(|(n, _)| n.as_str())
            .collect();
        assert_eq!(off, ["Reload panel", "Mute panel", "Unload panel"]);
        assert_eq!(t[3].0, "Float over the page");
    }

    #[test]
    fn titles_say_what_the_entry_will_do() {
        let panel = WebPanel {
            mobile: true,
            ..WebPanel::default()
        };
        let state = PanelState {
            loaded: true,
            muted: true,
            mode: PanelMode::Floating,
        };
        let t = titles(&panel_menu(&panel, state));
        let names: Vec<_> = t.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "Reload panel",
                "Use desktop layout",
                "Unmute panel",
                "Dock beside the page",
                "Open in new tab",
                "Unload panel",
                "Remove panel"
            ]
        );
        assert!(t.iter().all(|(_, on)| *on));
    }
}
