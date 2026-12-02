//! Web panels: small web pages docked beside the page, such as a chat, music or
//! notes, that stay loaded while the human browses. See ADR 0049.
//!
//! The list of panels comes from the settings, the same in every space and every
//! normal window. [`WebPanels`] is one window's side of it: which panel is open,
//! and the page each panel loaded in this window. A page is made the first time
//! its panel opens, and stays when the panel closes, so a chat keeps its place and
//! music keeps playing. Only "Unload panel", removing the panel or closing the
//! window gives it back. Idle tab unloading never sees panels: they are not tabs.
//!
//! A panel's page is a [`Tab`] that sits in no space, like a Glance's. It loads in
//! the Default profile, never reaches the broker and never shows to agents.
//!
//! - `layout`: where the open panel goes, its header and the icon bar.
//! - `menu`: the context menu of a panel's icon.

pub mod layout;
pub mod menu;

use std::collections::HashSet;

use tandem_core::TabId;
use tandem_settings::{PanelMode, PanelSettings, WebPanel};

use super::side_page::{self, PageReport};
use super::tab::Tab;

/// A panel's stable ID, from the settings.
pub type PanelId = u64;

/// What the window must do after the panel list changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelSync {
    /// Pages whose panel went away. Drop them.
    pub dropped: Vec<TabId>,
    /// Loaded pages whose phone layout setting changed, and the new setting.
    /// Switch the user agent and load the page again.
    pub mobile: Vec<(TabId, bool)>,
}

/// One window's web panels.
#[derive(Debug, Default)]
pub struct WebPanels {
    settings: PanelSettings,
    /// The panel showing, if any. One at a time.
    open: Option<PanelId>,
    /// The panel shown last, for the shortcut that opens one again.
    last: Option<PanelId>,
    /// Pages this window loaded, by panel, in the order they loaded.
    pages: Vec<(PanelId, Tab)>,
    /// Panels the human muted.
    muted: HashSet<PanelId>,
    /// Set when this window changed the list, until the settings are told.
    changed: bool,
}

impl WebPanels {
    /// The panels, in icon order.
    #[must_use]
    pub fn items(&self) -> &[WebPanel] {
        &self.settings.items
    }

    /// True when the human turned web panels on in Settings.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.settings.enabled
    }

    /// The whole section, as the settings file keeps it.
    #[must_use]
    pub fn settings(&self) -> &PanelSettings {
        &self.settings
    }

    /// Whether an open panel sits beside the page or over it.
    #[must_use]
    pub fn mode(&self) -> PanelMode {
        self.settings.mode
    }

    /// The panel with `id`.
    #[must_use]
    pub fn get(&self, id: PanelId) -> Option<&WebPanel> {
        self.settings.get(id)
    }

    /// The open panel.
    #[must_use]
    pub fn open(&self) -> Option<&WebPanel> {
        self.open.and_then(|id| self.get(id))
    }

    /// The open panel's ID.
    #[must_use]
    pub fn open_id(&self) -> Option<PanelId> {
        self.open
    }

    /// Takes the panel list from the settings, such as after another window or
    /// the settings page changed it. Closes and drops what went away.
    pub fn set_settings(&mut self, mut settings: PanelSettings) -> PanelSync {
        settings.tidy();
        let mut sync = PanelSync::default();
        let on = settings.enabled;
        self.pages
            .retain(|(id, tab)| match settings.get(*id).filter(|_| on) {
                None => {
                    sync.dropped.push(tab.id);
                    false
                }
                Some(new) => {
                    let was = self.settings.get(*id).is_some_and(|p| p.mobile);
                    if new.mobile != was {
                        sync.mobile.push((tab.id, new.mobile));
                    }
                    true
                }
            });
        self.settings = settings;
        let gone = |id: &mut Option<PanelId>| {
            if id.is_some_and(|i| self.settings.get(i).is_none()) {
                *id = None;
            }
        };
        gone(&mut self.open);
        gone(&mut self.last);
        if !on {
            self.open = None;
        }
        self.muted.retain(|id| self.settings.get(*id).is_some());
        sync
    }

    /// Changes the list from this window, as the settings would. Marks it changed,
    /// so the controller tells the settings and the other windows.
    pub fn edit(&mut self, f: impl FnOnce(&mut PanelSettings)) -> PanelSync {
        let mut next = self.settings.clone();
        f(&mut next);
        if next == self.settings {
            return PanelSync::default();
        }
        self.changed = true;
        self.set_settings(next)
    }

    /// True once, after this window changed the list.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Adds a panel for `url` and opens it. A page that already has a panel opens
    /// that one. Returns the panel, or `None` for a page that cannot be a panel.
    pub fn add(&mut self, url: &str, title: &str) -> (Option<PanelId>, PanelSync) {
        let mut added = None;
        let sync = self.edit(|s| added = s.add(url, title));
        if let Some(id) = added {
            self.show(id);
        }
        (added, sync)
    }

    /// Opens `id`, or closes it when it is the one open. Returns true when a
    /// panel is open after.
    pub fn toggle(&mut self, id: PanelId) -> bool {
        if self.open == Some(id) {
            self.open = None;
        } else {
            self.show(id);
        }
        self.open.is_some()
    }

    /// Closes the open panel, or opens the one shown last, or the first. For the
    /// shortcut. Returns true when a panel is open after.
    pub fn toggle_any(&mut self) -> bool {
        if self.open.take().is_some() {
            return false;
        }
        if !self.enabled() {
            return false;
        }
        let pick = self
            .last
            .or_else(|| self.settings.items.first().map(|p| p.id));
        if let Some(id) = pick {
            self.show(id);
        }
        self.open.is_some()
    }

    /// Closes the open panel. Its page stays loaded. Returns true if one was open.
    pub fn close(&mut self) -> bool {
        self.open.take().is_some()
    }

    fn show(&mut self, id: PanelId) {
        if self.enabled() && self.get(id).is_some() {
            self.open = Some(id);
            self.last = Some(id);
        }
    }

    /// The page `id` loaded in this window, if it has one.
    #[must_use]
    pub fn page(&self, id: PanelId) -> Option<&Tab> {
        self.pages.iter().find(|(p, _)| *p == id).map(|(_, t)| t)
    }

    /// The page for `id`, made on first use on the panel's own page. The bool is
    /// true when it was just made, so the window asks for its view.
    pub fn page_for(&mut self, id: PanelId) -> Option<(&Tab, bool)> {
        let panel = self.settings.get(id)?;
        let made = self.page(id).is_none();
        if made {
            let tab = Tab::new(panel.url.clone(), panel.title.clone());
            self.pages.push((id, tab));
        }
        self.page(id).map(|t| (t, made))
    }

    /// Lets go of `id`'s page and closes the panel if it was open. Returns the
    /// page's tab, to drop. The page loads again the next time the panel opens.
    pub fn unload(&mut self, id: PanelId) -> Option<TabId> {
        if self.open == Some(id) {
            self.open = None;
        }
        self.muted.remove(&id);
        let at = self.pages.iter().position(|(p, _)| *p == id)?;
        Some(self.pages.remove(at).1.id)
    }

    /// Lets go of every page, as the window closes.
    pub fn unload_all(&mut self) -> Vec<TabId> {
        self.open = None;
        self.muted.clear();
        self.pages.drain(..).map(|(_, t)| t.id).collect()
    }

    /// Every page this window holds for its panels.
    pub fn tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.pages.iter().map(|(_, t)| t.id)
    }

    /// True when `tab` is a panel's page.
    #[must_use]
    pub fn holds(&self, tab: TabId) -> bool {
        self.panel_of(tab).is_some()
    }

    /// The panel whose page is `tab`.
    #[must_use]
    pub fn panel_of(&self, tab: TabId) -> Option<PanelId> {
        self.pages
            .iter()
            .find(|(_, t)| t.id == tab)
            .map(|(p, _)| *p)
    }

    /// The open panel's page, while it has one.
    #[must_use]
    pub fn open_page(&self) -> Option<&Tab> {
        self.open.and_then(|id| self.page(id))
    }

    /// Takes a report from a panel's page. Returns true when the open panel's
    /// header should change.
    pub fn report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        let open = self.open;
        let Some((id, page)) = self.pages.iter_mut().find(|(_, t)| t.id == tab) else {
            return false;
        };
        side_page::apply(page, report) && open == Some(*id)
    }

    /// True when the human muted `id`.
    #[must_use]
    pub fn is_muted(&self, id: PanelId) -> bool {
        self.muted.contains(&id)
    }

    /// Mutes or unmutes `id`. Returns its page and whether it is muted now, or
    /// `None` when the panel has no page to mute.
    pub fn toggle_muted(&mut self, id: PanelId) -> Option<(TabId, bool)> {
        let tab = self.page(id)?.id;
        let muted = !self.muted.remove(&id);
        if muted {
            self.muted.insert(id);
        }
        Some((tab, muted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panels(urls: &[&str]) -> WebPanels {
        let mut s = PanelSettings {
            enabled: true,
            ..PanelSettings::default()
        };
        for url in urls {
            s.add(url, "");
        }
        let mut p = WebPanels::default();
        p.set_settings(s);
        p
    }

    #[test]
    fn turning_panels_off_closes_and_unloads_them_but_keeps_the_list() {
        let mut p = panels(&["https://a.test/", "https://b.test/"]);
        p.toggle(1);
        let tab = p.page_for(1).map(|(t, _)| t.id).unwrap();
        let mut off = p.settings().clone();
        off.enabled = false;
        let sync = p.set_settings(off);
        assert_eq!(sync.dropped, [tab]);
        assert_eq!(p.open_id(), None);
        assert_eq!(p.items().len(), 2);
        assert!(!p.toggle(1));
        assert!(!p.toggle_any());
        assert_eq!(p.open_id(), None);
    }

    #[test]
    fn one_panel_opens_at_a_time_and_toggles_shut() {
        let mut p = panels(&["https://a.test/", "https://b.test/"]);
        assert!(p.toggle(1));
        assert!(p.toggle(2));
        assert_eq!(p.open_id(), Some(2));
        assert!(!p.toggle(2));
        assert_eq!(p.open_id(), None);
    }

    #[test]
    fn the_shortcut_opens_the_last_panel_or_the_first() {
        let mut p = panels(&["https://a.test/", "https://b.test/"]);
        assert!(p.toggle_any());
        assert_eq!(p.open_id(), Some(1));
        p.toggle(2);
        assert!(!p.toggle_any());
        assert!(p.toggle_any());
        assert_eq!(p.open_id(), Some(2));
        assert!(!panels(&[]).toggle_any());
    }

    #[test]
    fn a_page_is_made_once_and_stays_when_the_panel_closes() {
        let mut p = panels(&["https://a.test/"]);
        let (tab, made) = p.page_for(1).map(|(t, m)| (t.id, m)).unwrap();
        assert!(made);
        assert_eq!(p.page(1).map(|t| t.url.as_str()), Some("https://a.test/"));
        assert_eq!(p.page_for(1).map(|(t, m)| (t.id, m)), Some((tab, false)));
        p.toggle(1);
        p.close();
        assert!(p.holds(tab));
        assert_eq!(p.panel_of(tab), Some(1));
        assert_eq!(p.page_for(9).map(|(t, _)| t.id), None);
    }

    #[test]
    fn unloading_closes_the_panel_and_gives_the_page_back() {
        let mut p = panels(&["https://a.test/"]);
        let tab = p.page_for(1).map(|(t, _)| t.id);
        p.toggle(1);
        assert_eq!(p.unload(1), tab);
        assert_eq!(p.open_id(), None);
        assert_eq!(p.unload(1), None);
        assert_eq!(p.tabs().count(), 0);
    }

    #[test]
    fn settings_from_elsewhere_drop_removed_panels_and_report_mobile_changes() {
        let mut p = panels(&["https://a.test/", "https://b.test/"]);
        let a = p.page_for(1).map(|(t, _)| t.id).unwrap();
        let b = p.page_for(2).map(|(t, _)| t.id).unwrap();
        p.toggle(1);
        let mut next = p.settings().clone();
        next.remove(1);
        // New panels start in the phone layout. Switch this one to the desktop's.
        if let Some(panel) = next.get_mut(2) {
            panel.mobile = false;
        }
        let sync = p.set_settings(next);
        assert_eq!(sync.dropped, [a]);
        assert_eq!(sync.mobile, [(b, false)]);
        assert_eq!(p.open_id(), None);
        assert!(!p.take_changed(), "the settings already know");
    }

    #[test]
    fn edits_here_are_marked_for_the_settings() {
        let mut p = panels(&["https://a.test/"]);
        p.edit(|s| s.mode = PanelMode::Floating);
        assert!(p.take_changed());
        assert!(!p.take_changed());
        p.edit(|s| s.mode = PanelMode::Floating);
        assert!(!p.take_changed(), "no change, nothing to tell");
    }

    #[test]
    fn adding_opens_the_panel_and_a_repeat_opens_the_same_one() {
        let mut p = panels(&[]);
        assert_eq!(p.add("https://a.test/", "A").0, Some(1));
        assert_eq!(p.open_id(), Some(1));
        p.close();
        assert_eq!(p.add("https://a.test/", "A").0, Some(1));
        assert_eq!(p.open_id(), Some(1));
        assert_eq!(p.items().len(), 1);
        assert_eq!(p.add("chrome://settings", "").0, None);
    }

    #[test]
    fn reports_change_the_header_only_for_the_open_panel() {
        let mut p = panels(&["https://a.test/", "https://b.test/"]);
        let a = p.page_for(1).map(|(t, _)| t.id).unwrap();
        let b = p.page_for(2).map(|(t, _)| t.id).unwrap();
        p.toggle(1);
        assert!(p.report(a, PageReport::Title("Inbox")));
        assert!(!p.report(b, PageReport::Title("Music")));
        assert_eq!(p.page(2).map(|t| t.title.as_str()), Some("Music"));
        assert!(!p.report(TabId::new(), PageReport::Title("x")));
    }

    #[test]
    fn muting_needs_a_page() {
        let mut p = panels(&["https://a.test/"]);
        assert_eq!(p.toggle_muted(1), None);
        let tab = p.page_for(1).map(|(t, _)| t.id).unwrap();
        assert_eq!(p.toggle_muted(1), Some((tab, true)));
        assert!(p.is_muted(1));
        assert_eq!(p.toggle_muted(1), Some((tab, false)));
        p.toggle_muted(1);
        p.unload(1);
        assert!(!p.is_muted(1));
    }

    #[test]
    fn closing_the_window_lets_go_of_every_page() {
        let mut p = panels(&["https://a.test/", "https://b.test/"]);
        p.page_for(1);
        p.page_for(2);
        p.toggle(2);
        assert_eq!(p.unload_all().len(), 2);
        assert_eq!(p.open_id(), None);
    }
}
