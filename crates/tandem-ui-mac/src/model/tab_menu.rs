//! The context menus of a tab row, an Essentials tile and a folder header:
//! which entries they show and what they do.
//!
//! The AppKit layer turns [`tab_menu`] and [`folder_menu`] into an `NSMenu`.
//! Each entry carries its [`TabAction`] as an integer tag, as menu bar items
//! carry a command.

use tandem_core::TabId;

use super::browser::{Browser, FolderId, Section};

/// Something the tab menu can do to its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabAction {
    /// Open a copy of the page below the tab.
    Duplicate,
    /// Move the tab to the space at this index.
    MoveToSpace(usize),
    /// Pin the tab.
    Pin,
    /// Unpin the tab.
    Unpin,
    /// Load the page the tab was pinned on.
    BackToPinned,
    /// Make the current page the pinned one.
    ReplacePinned,
    /// Close the unpinned tabs below this one.
    CloseBelow,
    /// Close every other unpinned tab in the space.
    CloseOthers,
    /// Close the tab. A pinned tab unloads.
    Close,
    /// Unpin and close a pinned tab, so it leaves the sidebar.
    Remove,
    /// Add the tab to its profile's Essentials.
    AddEssential,
    /// Take the tab out of the Essentials, to the top of the space's tabs.
    RemoveEssential,
    /// Make a folder holding this tab, where the tab is: in the Pinned
    /// section or the tab list.
    NewFolder,
    /// Take a tab out of its folder.
    LeaveFolder,
    /// Show the tab beside the tab showing, or beside the next one.
    Split,
    /// Turn ad and tracker blocking on (`true`) or off for the tab's site.
    SiteBlocking(bool),
    /// Trade the panes of the tab's split view.
    SwapSplit,
    /// End the tab's split view. Both tabs stay open.
    Unsplit,
    /// Folder menu: rename the folder.
    RenameFolder,
    /// Folder menu: delete the folder, its tabs stay where they are.
    DeleteFolderKeepTabs,
    /// Folder menu: delete the folder and close its tabs.
    DeleteFolderCloseTabs,
    /// Folder menu: move a folder of the tab list, tabs and all, to Pinned.
    PinFolder,
    /// Folder menu: move a pinned folder, tabs and all, to the tab list.
    UnpinFolder,
    /// Space menu: rename the space.
    RenameSpace,
    /// Space switcher: make a new space.
    NewSpace,
    /// Tab row menu: open a new tab.
    NewTab,
    /// Tab row menu: reopen the last closed tab.
    ReopenClosed,
    /// Tab row menu: list the closed tabs.
    ShowClosed,
    /// Tab row menu: close your loose tabs, as "Clear" does in the sidebar.
    Clear,
    /// Tab menu: make the tab's page a web panel, and open it.
    AddPanel,
    /// Panel menu: load the panel's page again.
    PanelReload,
    /// Panel menu: ask for the phone layout, or the desktop one again.
    PanelMobile,
    /// Panel menu: mute or unmute the panel.
    PanelMute,
    /// Panel menu: float panels over the page, or dock them beside it.
    PanelMode,
    /// Panel menu: open the panel's page as a tab.
    PanelOpenTab,
    /// Panel menu: give the panel's page back. It loads again when opened.
    PanelUnload,
    /// Panel menu: remove the panel.
    PanelRemove,
    /// Agent tab: the human takes the tab.
    TakeOver,
    /// Agent tab: the human hands it back to the agent.
    HandBack,
    /// Agent tab: the human keeps it, and the agent cannot take it back.
    KeepControl,
    /// Agent tab: the human still has it, but the agent may take it back.
    StopKeeping,
}

/// Lowest tag of a "Move to space" entry. The space index is added to it.
const SPACE_TAG: isize = 100;

impl TabAction {
    /// The action's name for usage telemetry, such as `add_essential`. Never the
    /// space or profile it names, only the kind.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::MoveToSpace(_) => "move_to_space",
            Self::Pin => "pin",
            Self::Unpin => "unpin",
            Self::BackToPinned => "back_to_pinned",
            Self::ReplacePinned => "replace_pinned",
            Self::CloseBelow => "close_below",
            Self::CloseOthers => "close_others",
            Self::Close => "close",
            Self::Remove => "remove",
            Self::AddEssential => "add_essential",
            Self::RemoveEssential => "remove_essential",
            Self::NewFolder => "new_folder",
            Self::LeaveFolder => "leave_folder",
            Self::Split => "split",
            Self::SiteBlocking(true) => "site_blocking_on",
            Self::SiteBlocking(false) => "site_blocking_off",
            Self::SwapSplit => "swap_split",
            Self::Unsplit => "unsplit",
            Self::RenameFolder => "rename_folder",
            Self::DeleteFolderKeepTabs => "delete_folder_keep_tabs",
            Self::DeleteFolderCloseTabs => "delete_folder_close_tabs",
            Self::PinFolder => "pin_folder",
            Self::UnpinFolder => "unpin_folder",
            Self::RenameSpace => "rename_space",
            Self::NewSpace => "new_space",
            Self::NewTab => "new_tab",
            Self::ReopenClosed => "reopen_closed",
            Self::ShowClosed => "show_closed",
            Self::Clear => "clear",
            Self::AddPanel => "add_panel",
            Self::PanelReload => "panel_reload",
            Self::PanelMobile => "panel_mobile",
            Self::PanelMute => "panel_mute",
            Self::PanelMode => "panel_mode",
            Self::PanelOpenTab => "panel_open_tab",
            Self::PanelUnload => "panel_unload",
            Self::PanelRemove => "panel_remove",
            Self::TakeOver => "take_over",
            Self::HandBack => "hand_back",
            Self::KeepControl => "keep_control",
            Self::StopKeeping => "stop_keeping",
        }
    }

    /// Encodes the action as a menu item tag. Never zero, AppKit's default tag.
    #[must_use]
    pub fn tag(self) -> isize {
        match self {
            Self::Duplicate => 1,
            Self::Pin => 2,
            Self::Unpin => 3,
            Self::BackToPinned => 4,
            Self::ReplacePinned => 5,
            Self::CloseBelow => 6,
            Self::CloseOthers => 7,
            Self::Close => 8,
            Self::Remove => 9,
            Self::AddEssential => 10,
            Self::RemoveEssential => 11,
            Self::NewFolder => 12,
            Self::LeaveFolder => 13,
            Self::Split => 14,
            Self::SwapSplit => 15,
            Self::Unsplit => 16,
            Self::SiteBlocking(false) => 17,
            Self::SiteBlocking(true) => 18,
            Self::RenameFolder => 20,
            Self::DeleteFolderKeepTabs => 21,
            Self::DeleteFolderCloseTabs => 22,
            Self::PinFolder => 23,
            Self::UnpinFolder => 24,
            Self::AddPanel => 40,
            Self::PanelReload => 41,
            Self::PanelMobile => 42,
            Self::PanelMute => 43,
            Self::PanelMode => 44,
            Self::PanelOpenTab => 45,
            Self::PanelUnload => 46,
            Self::PanelRemove => 47,
            Self::TakeOver => 50,
            Self::HandBack => 51,
            Self::KeepControl => 52,
            Self::StopKeeping => 53,
            Self::RenameSpace => 30,
            Self::NewSpace => 31,
            Self::NewTab => 32,
            Self::ReopenClosed => 33,
            Self::ShowClosed => 34,
            Self::Clear => 35,
            Self::MoveToSpace(i) => {
                SPACE_TAG + isize::try_from(i).unwrap_or(isize::MAX - SPACE_TAG)
            }
        }
    }

    /// Decodes a menu item tag.
    #[must_use]
    pub fn from_tag(tag: isize) -> Option<Self> {
        Some(match tag {
            1 => Self::Duplicate,
            2 => Self::Pin,
            3 => Self::Unpin,
            4 => Self::BackToPinned,
            5 => Self::ReplacePinned,
            6 => Self::CloseBelow,
            7 => Self::CloseOthers,
            8 => Self::Close,
            9 => Self::Remove,
            10 => Self::AddEssential,
            11 => Self::RemoveEssential,
            12 => Self::NewFolder,
            13 => Self::LeaveFolder,
            14 => Self::Split,
            15 => Self::SwapSplit,
            16 => Self::Unsplit,
            17 => Self::SiteBlocking(false),
            18 => Self::SiteBlocking(true),
            20 => Self::RenameFolder,
            21 => Self::DeleteFolderKeepTabs,
            22 => Self::DeleteFolderCloseTabs,
            23 => Self::PinFolder,
            24 => Self::UnpinFolder,
            40 => Self::AddPanel,
            41 => Self::PanelReload,
            42 => Self::PanelMobile,
            43 => Self::PanelMute,
            44 => Self::PanelMode,
            45 => Self::PanelOpenTab,
            46 => Self::PanelUnload,
            47 => Self::PanelRemove,
            50 => Self::TakeOver,
            51 => Self::HandBack,
            52 => Self::KeepControl,
            53 => Self::StopKeeping,
            30 => Self::RenameSpace,
            31 => Self::NewSpace,
            32 => Self::NewTab,
            33 => Self::ReopenClosed,
            34 => Self::ShowClosed,
            35 => Self::Clear,
            t if t >= SPACE_TAG => Self::MoveToSpace(usize::try_from(t - SPACE_TAG).ok()?),
            _ => return None,
        })
    }
}

/// One line of the tab menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// A clickable entry.
    Item {
        /// Title, sentence case.
        title: String,
        /// What it does.
        action: TabAction,
        /// False greys it out.
        enabled: bool,
    },
    /// An entry that opens a submenu.
    Submenu {
        /// Title, sentence case.
        title: String,
        /// The submenu's entries.
        entries: Vec<MenuEntry>,
    },
    /// A divider.
    Separator,
}

pub(super) fn item(title: &str, action: TabAction, enabled: bool) -> MenuEntry {
    MenuEntry::Item {
        title: title.to_owned(),
        action,
        enabled,
    }
}

/// The menu for one tab row, or nothing for a tab this browser does not hold.
///
/// Pin entries are left out of agent tabs, which live in their own group, and
/// bulk closes are left out of them too: those close your tabs, not the agent's.
/// Agent tabs never become Essentials or join folders.
#[must_use]
pub fn tab_menu(browser: &Browser, tab: TabId) -> Vec<MenuEntry> {
    let (Some(t), Some(space_index)) = (browser.tab(tab), browser.space_index_of(tab)) else {
        return Vec::new();
    };
    let Some((section, _)) = browser.position(tab) else {
        return Vec::new();
    };
    let mut menu = super::agent_menu::entries(browser, tab);
    menu.push(item("Duplicate tab", TabAction::Duplicate, true));
    menu.extend(super::split_menu::entries(browser, tab));
    if section.is_window_wide() {
        let away = t.left_pinned_page();
        menu.extend([
            MenuEntry::Separator,
            item("Remove from Essentials", TabAction::RemoveEssential, true),
            item("Back to pinned page", TabAction::BackToPinned, away),
            item(
                "Replace pinned page with current",
                TabAction::ReplacePinned,
                away,
            ),
            MenuEntry::Separator,
            item("Unload tab", TabAction::Close, true),
        ]);
        return menu;
    }
    let agent = section.holds_agents();

    if browser.spaces().len() > 1 {
        let entries = browser
            .spaces()
            .iter()
            .enumerate()
            .map(|(i, s)| item(s.name(), TabAction::MoveToSpace(i), i != space_index))
            .collect();
        menu.push(MenuEntry::Submenu {
            title: "Move to space".to_owned(),
            entries,
        });
    }

    if !agent {
        menu.push(MenuEntry::Separator);
        if section == Section::Pinned {
            menu.push(item("Unpin tab", TabAction::Unpin, true));
            let away = t.left_pinned_page();
            menu.push(item("Back to pinned page", TabAction::BackToPinned, away));
            menu.push(item(
                "Replace pinned page with current",
                TabAction::ReplacePinned,
                away,
            ));
        } else {
            menu.push(item("Pin tab", TabAction::Pin, true));
        }
        let room = browser.can_add_essential(tab);
        menu.push(item("Add to Essentials", TabAction::AddEssential, room));
        menu.push(item("New folder with tab", TabAction::NewFolder, true));
        if super::web_panel::menu::can_be_panel(&t.url) {
            menu.push(item("Add to web panels", TabAction::AddPanel, true));
        }
        let space = &browser.spaces()[space_index];
        if space.folder_of(tab).is_some() {
            menu.push(item("Remove from folder", TabAction::LeaveFolder, true));
        }
    }

    menu.push(MenuEntry::Separator);
    if !agent {
        let below = !browser.tabs_below(tab).is_empty();
        let others = !browser.other_tabs(tab).is_empty();
        menu.push(item("Close tabs below", TabAction::CloseBelow, below));
        menu.push(item("Close other tabs", TabAction::CloseOthers, others));
    }
    if section.keeps_tabs() {
        menu.push(item("Unload tab", TabAction::Close, true));
        menu.push(item("Remove pinned tab", TabAction::Remove, true));
    } else {
        menu.push(item("Close tab", TabAction::Close, true));
    }
    menu
}

/// The tab menu's entry that turns blocking off or on for the tab's site, where
/// `blocking` says whether it is on now. It goes in a group of its own above the
/// closing entries. `None`, for a page not on a web site, adds nothing.
pub fn add_site_blocking(menu: &mut Vec<MenuEntry>, blocking: Option<bool>) {
    let Some(on) = blocking else {
        return;
    };
    let entry = item(site_blocking_title(on), TabAction::SiteBlocking(!on), true);
    let at = menu
        .iter()
        .rposition(|e| *e == MenuEntry::Separator)
        .unwrap_or(menu.len());
    menu.splice(at..at, [MenuEntry::Separator, entry]);
}

/// The words for the action that flips blocking on a site where it is `on` now.
#[must_use]
pub const fn site_blocking_title(on: bool) -> &'static str {
    if on {
        "Turn off blocking on this site"
    } else {
        "Turn on blocking on this site"
    }
}

/// The menu for a folder header, or nothing for a folder this browser does not hold.
/// A pinned folder can be unpinned to the tab list, and one there pinned.
#[must_use]
pub fn folder_menu(browser: &Browser, folder: FolderId) -> Vec<MenuEntry> {
    let Some(section) = browser.folder_section(folder) else {
        return Vec::new();
    };
    let (move_item, keep) = if section == Section::Pinned {
        (
            item("Unpin folder", TabAction::UnpinFolder, true),
            "Keep its tabs pinned",
        )
    } else {
        (
            item("Pin folder", TabAction::PinFolder, true),
            "Keep its tabs",
        )
    };
    vec![
        item("Rename folder…", TabAction::RenameFolder, true),
        move_item,
        MenuEntry::Separator,
        MenuEntry::Submenu {
            title: "Delete folder".to_owned(),
            entries: vec![
                item(keep, TabAction::DeleteFolderKeepTabs, true),
                item("Close its tabs", TabAction::DeleteFolderCloseTabs, true),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menu: &[MenuEntry]) -> Vec<&str> {
        menu.iter()
            .filter_map(|e| match e {
                MenuEntry::Item { title, .. } | MenuEntry::Submenu { title, .. } => {
                    Some(title.as_str())
                }
                MenuEntry::Separator => None,
            })
            .collect()
    }

    fn enabled(menu: &[MenuEntry], action: TabAction) -> Option<bool> {
        menu.iter().find_map(|e| match e {
            MenuEntry::Item {
                action: a, enabled, ..
            } if *a == action => Some(*enabled),
            _ => None,
        })
    }

    #[test]
    fn tags_round_trip() {
        let all = [
            TabAction::Duplicate,
            TabAction::MoveToSpace(0),
            TabAction::MoveToSpace(7),
            TabAction::Pin,
            TabAction::Unpin,
            TabAction::BackToPinned,
            TabAction::ReplacePinned,
            TabAction::CloseBelow,
            TabAction::CloseOthers,
            TabAction::Close,
            TabAction::Remove,
            TabAction::AddEssential,
            TabAction::RemoveEssential,
            TabAction::NewFolder,
            TabAction::LeaveFolder,
            TabAction::Split,
            TabAction::SwapSplit,
            TabAction::Unsplit,
            TabAction::SiteBlocking(false),
            TabAction::SiteBlocking(true),
            TabAction::RenameFolder,
            TabAction::DeleteFolderKeepTabs,
            TabAction::DeleteFolderCloseTabs,
            TabAction::PinFolder,
            TabAction::UnpinFolder,
            TabAction::AddPanel,
            TabAction::PanelReload,
            TabAction::PanelMobile,
            TabAction::PanelMute,
            TabAction::PanelMode,
            TabAction::PanelOpenTab,
            TabAction::PanelUnload,
            TabAction::PanelRemove,
        ];
        for action in all {
            assert_ne!(action.tag(), 0);
            assert_eq!(TabAction::from_tag(action.tag()), Some(action));
            // Usage telemetry sends the name: a short snake_case word, never the
            // space or profile the action names.
            let name = action.name();
            assert!(
                name.len() <= 40 && name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{name}"
            );
        }
        assert_eq!(
            TabAction::MoveToSpace(0).name(),
            TabAction::MoveToSpace(7).name()
        );
        assert_eq!(TabAction::from_tag(0), None);
        assert_eq!(TabAction::from_tag(-3), None);
    }

    #[test]
    fn plain_tab_menu() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://a.test/", "A");
        let menu = tab_menu(&b, a);
        assert_eq!(
            titles(&menu),
            [
                "Duplicate tab",
                "Pin tab",
                "Add to Essentials",
                "New folder with tab",
                "Add to web panels",
                "Close tabs below",
                "Close other tabs",
                "Close tab"
            ]
        );
        assert_eq!(enabled(&menu, TabAction::CloseBelow), Some(false));
        b.open_tab("https://b.test/", "B");
        assert_eq!(enabled(&tab_menu(&b, a), TabAction::CloseBelow), Some(true));
    }

    #[test]
    fn pinned_tab_offers_its_pinned_page() {
        let mut b = Browser::new("Home");
        let mail = b.open_tab("https://mail.test/", "Mail");
        b.set_pinned(mail, true).unwrap();
        let menu = tab_menu(&b, mail);
        assert!(titles(&menu).contains(&"Unpin tab"));
        assert!(titles(&menu).contains(&"Unload tab"));
        assert_eq!(enabled(&menu, TabAction::BackToPinned), Some(false));
        b.set_url(mail, "https://mail.test/other").unwrap();
        let menu = tab_menu(&b, mail);
        assert_eq!(enabled(&menu, TabAction::BackToPinned), Some(true));
        assert_eq!(enabled(&menu, TabAction::ReplacePinned), Some(true));
    }

    #[test]
    fn agent_tabs_have_no_pin_or_bulk_close() {
        let mut b = Browser::new("Home");
        b.add_space("Work");
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let menu = tab_menu(&b, agent);
        assert_eq!(
            titles(&menu),
            [
                "Take over",
                "Keep control",
                "Duplicate tab",
                "Move to space",
                "Close tab"
            ]
        );
        let Some(MenuEntry::Submenu { entries, .. }) = menu.get(4) else {
            panic!("move to space submenu");
        };
        assert_eq!(enabled(entries, TabAction::MoveToSpace(0)), Some(false));
        assert_eq!(enabled(entries, TabAction::MoveToSpace(1)), Some(true));
    }

    #[test]
    fn site_blocking_sits_above_the_closing_entries() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://news.test/", "News");
        let mut menu = tab_menu(&b, a);
        add_site_blocking(&mut menu, Some(true));
        let t = titles(&menu);
        let at = t
            .iter()
            .position(|t| *t == "Turn off blocking on this site");
        assert_eq!(at, Some(t.len() - 4), "{t:?}");
        assert_eq!(enabled(&menu, TabAction::SiteBlocking(false)), Some(true));
        let n = menu.len();
        assert_eq!(menu[n - 6], MenuEntry::Separator);
        assert_eq!(menu[n - 4], MenuEntry::Separator);
    }

    #[test]
    fn site_blocking_offers_the_other_state() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://news.test/", "News");
        let mut menu = tab_menu(&b, a);
        add_site_blocking(&mut menu, Some(false));
        assert!(titles(&menu).contains(&"Turn on blocking on this site"));
        assert_eq!(enabled(&menu, TabAction::SiteBlocking(true)), Some(true));
    }

    #[test]
    fn pages_off_the_web_have_no_site_blocking() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://news.test/", "News");
        let before = tab_menu(&b, a);
        let mut menu = before.clone();
        add_site_blocking(&mut menu, None);
        assert_eq!(menu, before);
    }

    #[test]
    fn unknown_tab_has_no_menu() {
        assert!(tab_menu(&Browser::default(), TabId::new()).is_empty());
    }

    #[test]
    fn essential_tile_menu_offers_its_way_out_and_its_page() {
        let mut b = Browser::new("Home");
        b.add_space("Work");
        let mail = b.open_tab("https://mail.test/", "Mail");
        b.add_essential(mail, 0).unwrap();
        let menu = tab_menu(&b, mail);
        assert_eq!(
            titles(&menu),
            [
                "Duplicate tab",
                "Remove from Essentials",
                "Back to pinned page",
                "Replace pinned page with current",
                "Unload tab"
            ]
        );
        assert_eq!(enabled(&menu, TabAction::BackToPinned), Some(false));
    }

    #[test]
    fn full_grid_greys_out_add_and_folders_offer_a_way_out() {
        let mut b = Browser::new("Home");
        for i in 0..crate::model::MAX_ESSENTIALS {
            let t = b.open_tab(format!("https://e{i}.test/"), "");
            b.add_essential(t, usize::MAX).unwrap();
        }
        let a = b.open_tab("https://a.test/", "A");
        assert_eq!(
            enabled(&tab_menu(&b, a), TabAction::AddEssential),
            Some(false)
        );
        let f = b.new_folder(&[a], Section::Pinned, None).unwrap().unwrap();
        let menu = tab_menu(&b, a);
        assert_eq!(enabled(&menu, TabAction::LeaveFolder), Some(true));
        let folder = folder_menu(&b, f);
        assert_eq!(
            titles(&folder),
            ["Rename folder…", "Unpin folder", "Delete folder"]
        );
        let Some(MenuEntry::Submenu { entries, .. }) = folder.get(3) else {
            panic!("delete submenu");
        };
        assert_eq!(
            enabled(entries, TabAction::DeleteFolderCloseTabs),
            Some(true)
        );
        b.delete_folder(f, false);
        assert!(folder_menu(&b, f).is_empty());
    }

    #[test]
    fn a_folder_in_the_tab_list_offers_to_pin_and_keeps_its_tabs_loose() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://a.test/", "A");
        let f = b.new_folder_here(&[a], None).unwrap().unwrap();
        assert_eq!(b.folder_section(f), Some(Section::Tabs));
        let folder = folder_menu(&b, f);
        assert_eq!(
            titles(&folder),
            ["Rename folder…", "Pin folder", "Delete folder"]
        );
        let Some(MenuEntry::Submenu { entries, .. }) = folder.get(3) else {
            panic!("delete submenu");
        };
        assert_eq!(titles(entries), ["Keep its tabs", "Close its tabs"]);
        let menu = tab_menu(&b, a);
        assert_eq!(enabled(&menu, TabAction::LeaveFolder), Some(true));
        assert_eq!(enabled(&menu, TabAction::Pin), Some(true));
    }
}
