//! The web panels section: small web pages docked beside the page, such as a chat,
//! music or notes, that stay loaded while the human browses.
//!
//! Panels are the same in every space and every normal window, so they live here
//! and not in the saved session. Each window loads its own page for a panel the
//! first time the human opens it there.

use serde::{Deserialize, Serialize};

use crate::appearance::Choice;

/// Narrowest a panel gets, in points.
pub const MIN_WIDTH: u32 = 280;
/// Widest a panel gets, in points.
pub const MAX_WIDTH: u32 = 720;
/// A new panel's width, in points.
pub const DEFAULT_WIDTH: u32 = 400;
/// Most panels kept. Past this, adding one does nothing.
pub const MAX_PANELS: usize = 12;

/// Hosts that send a phone browser away, to a page that pushes their app, so
/// their panels start on the desktop site. Checked by hand, December 2026.
const DESKTOP_ONLY: &[&str] = &["app.slack.com", "web.whatsapp.com"];

/// Whether a new panel for `url` starts in the phone layout. A panel is about a
/// phone's width, so most sites fit it better that way.
#[must_use]
pub(crate) fn starts_in_phone_layout(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
    !DESKTOP_ONLY.iter().any(|h| host.eq_ignore_ascii_case(h))
}

/// The environment variable that turns web panels on, while they are a prototype.
pub const FLAG: &str = "TANDEM_WEB_PANELS";

/// Whether `TANDEM_WEB_PANELS` asks for web panels: `1`, `true` or `on`.
#[must_use]
pub fn enabled_by_env() -> bool {
    std::env::var(FLAG).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "on"))
}

/// The web panels section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelSettings {
    /// Shows the panel icons, menu items and commands. Set at launch from
    /// [`FLAG`] while panels are a prototype, and never saved.
    #[serde(skip)]
    pub enabled: bool,
    /// Whether an open panel sits beside the page or floats over it.
    pub mode: PanelMode,
    /// The panels, in the order their icons show.
    pub items: Vec<WebPanel>,
}

/// How an open panel sits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelMode {
    /// Beside the page, which narrows to make room.
    #[default]
    Docked,
    /// Over the page, as a card. The page keeps its width.
    Floating,
}

impl Choice for PanelMode {
    const ALL: &'static [Self] = &[Self::Docked, Self::Floating];

    fn label(self) -> &'static str {
        match self {
            Self::Docked => "Beside the page",
            Self::Floating => "Over the page",
        }
    }
}

/// One web panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebPanel {
    /// Stable for the panel's life, so windows agree on which panel is which.
    pub id: u64,
    /// The page it opens on.
    pub url: String,
    /// The page title when it was added, for the icon's tooltip.
    pub title: String,
    /// Its width, in points, between [`MIN_WIDTH`] and [`MAX_WIDTH`].
    pub width: u32,
    /// Asks sites for their phone layout, which fits a narrow panel. New panels
    /// start with it, unless [`starts_in_phone_layout`] says the site refuses it.
    pub mobile: bool,
}

impl Default for WebPanel {
    fn default() -> Self {
        Self {
            id: 0,
            url: String::new(),
            title: String::new(),
            width: DEFAULT_WIDTH,
            mobile: false,
        }
    }
}

impl PanelSettings {
    /// The panel with `id`.
    #[must_use]
    pub fn get(&self, id: u64) -> Option<&WebPanel> {
        self.items.iter().find(|p| p.id == id)
    }

    /// The panel with `id`, to change.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut WebPanel> {
        self.items.iter_mut().find(|p| p.id == id)
    }

    /// Adds a panel for `url` at the end and returns its ID. A page that already
    /// has a panel returns that panel. Only `http` and `https` pages, and no more
    /// than [`MAX_PANELS`].
    pub fn add(&mut self, url: &str, title: &str) -> Option<u64> {
        let url = url.trim();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return None;
        }
        if let Some(same) = self.items.iter().find(|p| p.url == url) {
            return Some(same.id);
        }
        if self.items.len() >= MAX_PANELS {
            return None;
        }
        let id = self.items.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        self.items.push(WebPanel {
            id,
            url: url.to_owned(),
            title: title.trim().to_owned(),
            mobile: starts_in_phone_layout(url),
            ..WebPanel::default()
        });
        Some(id)
    }

    /// Removes the panel with `id`. Returns true if there was one.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|p| p.id != id);
        self.items.len() != before
    }

    /// Puts every width back in range and drops panels with no page or a
    /// repeated ID, as a hand-edited file might have.
    pub fn tidy(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.items
            .retain(|p| !p.url.is_empty() && seen.insert(p.id));
        for p in &mut self.items {
            p.width = p.width.clamp(MIN_WIDTH, MAX_WIDTH);
        }
        self.items.truncate(MAX_PANELS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn an_older_file_has_no_panels() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert_eq!(s.panels, PanelSettings::default());
        assert_eq!(s.panels.mode, PanelMode::Docked);
        assert!(!s.panels.enabled, "panels start off");
        Ok(())
    }

    #[test]
    fn the_flag_is_never_saved() -> Result<(), serde_json::Error> {
        let on = PanelSettings {
            enabled: true,
            ..PanelSettings::default()
        };
        let json = serde_json::to_string(&on)?;
        assert!(!json.contains("enabled"), "{json}");
        let back: PanelSettings = serde_json::from_str(r#"{"enabled":true}"#)?;
        assert!(!back.enabled);
        Ok(())
    }

    #[test]
    fn panels_round_trip() -> Result<(), serde_json::Error> {
        let mut panels = PanelSettings::default();
        let id = panels.add("https://chat.example/", "Chat");
        panels.mode = PanelMode::Floating;
        let back: PanelSettings = serde_json::from_str(&serde_json::to_string(&panels)?)?;
        assert_eq!(back, panels);
        assert_eq!(
            back.get(id.unwrap_or(0)).map(|p| p.width),
            Some(DEFAULT_WIDTH)
        );
        Ok(())
    }

    #[test]
    fn a_missing_field_takes_its_default() -> Result<(), serde_json::Error> {
        let s: PanelSettings =
            serde_json::from_str(r#"{"items":[{"id":3,"url":"https://a.test/"}]}"#)?;
        assert_eq!(s.items[0].width, DEFAULT_WIDTH);
        assert!(!s.items[0].mobile);
        Ok(())
    }

    #[test]
    fn adding_keeps_one_panel_per_page_and_web_pages_only() {
        let mut p = PanelSettings::default();
        let a = p.add("https://a.test/", "A");
        assert_eq!(a, Some(1));
        assert_eq!(p.add(" https://a.test/ ", "Again"), a);
        assert_eq!(p.add("https://b.test/", "B"), Some(2));
        assert_eq!(p.add("file:///etc/hosts", ""), None);
        assert_eq!(p.add("about:blank", ""), None);
        assert_eq!(p.items.len(), 2);
        assert!(p.remove(1));
        assert!(!p.remove(1));
        // IDs never come back while a later panel holds a higher one.
        assert_eq!(p.add("https://c.test/", "C"), Some(3));
    }

    #[test]
    fn new_panels_start_in_the_phone_layout_unless_the_site_refuses_it() {
        let mut p = PanelSettings::default();
        let mobile = |p: &PanelSettings, id: Option<u64>| p.get(id.unwrap_or(0)).map(|w| w.mobile);
        let notion = p.add("https://www.notion.so/", "Notion");
        assert_eq!(mobile(&p, notion), Some(true));
        let slack = p.add("https://app.slack.com/client/T1", "Slack");
        assert_eq!(mobile(&p, slack), Some(false));
        let chat = p.add("https://WEB.WhatsApp.com:443/", "WhatsApp");
        assert_eq!(mobile(&p, chat), Some(false));
        // Only the host counts, not a path that happens to name one.
        assert!(starts_in_phone_layout("https://example.test/app.slack.com"));
    }

    #[test]
    fn adding_stops_at_the_limit() {
        let mut p = PanelSettings::default();
        for i in 0..MAX_PANELS {
            assert!(p.add(&format!("https://{i}.test/"), "").is_some());
        }
        assert_eq!(p.add("https://more.test/", ""), None);
    }

    #[test]
    fn tidy_mends_a_hand_edited_file() {
        let mut p = PanelSettings {
            enabled: true,
            mode: PanelMode::Docked,
            items: vec![
                WebPanel {
                    id: 1,
                    url: "https://a.test/".into(),
                    width: 10,
                    ..WebPanel::default()
                },
                WebPanel {
                    id: 1,
                    url: "https://dup.test/".into(),
                    ..WebPanel::default()
                },
                WebPanel {
                    id: 2,
                    url: String::new(),
                    ..WebPanel::default()
                },
                WebPanel {
                    id: 3,
                    url: "https://c.test/".into(),
                    width: 9000,
                    ..WebPanel::default()
                },
            ],
        };
        p.tidy();
        let widths: Vec<_> = p.items.iter().map(|w| (w.id, w.width)).collect();
        assert_eq!(widths, [(1, MIN_WIDTH), (3, MAX_WIDTH)]);
    }

    #[test]
    fn modes_read_as_where_the_panel_sits() {
        let labels: Vec<_> = PanelMode::ALL.iter().map(|m| m.label()).collect();
        assert_eq!(labels, ["Beside the page", "Over the page"]);
    }
}
