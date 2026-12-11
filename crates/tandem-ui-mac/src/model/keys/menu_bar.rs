//! The menu bar's layout: every menu, item and key equivalent, as plain data.
//!
//! The AppKit layer renders this as it stands, so the keys a menu shows and the
//! keys that work come from one table: the active [`super::Keymap`] for chrome
//! commands, plus the standard Mac items AppKit handles itself. After the human
//! changes a shortcut, the AppKit layer builds the bar again from here.

use super::{Command, MenuGroup, Modifiers, Shortcut, active};

impl Modifiers {
    /// Control and Command.
    pub const CMD_CTRL: Self = Self {
        command: true,
        shift: false,
        control: true,
        option: false,
    };

    /// Control, Command and Shift.
    pub const CMD_CTRL_SHIFT: Self = Self {
        command: true,
        shift: true,
        control: true,
        option: false,
    };
}

/// A standard Mac menu item, handled through the responder chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemAction {
    /// Open settings. The app delegate answers it.
    Settings,
    /// Check for a new version now. The app delegate answers it, and hides it in
    /// builds that cannot update.
    CheckForUpdates,
    /// Restart into a new version that has downloaded. The app delegate answers it.
    /// The menu has it only once an update is ready. See ADR 0069.
    RestartToUpdate,
    /// Show the welcome window again.
    Welcome,
    /// Hide the app.
    Hide,
    /// Quit the app.
    Quit,
    /// Undo in the focused text field.
    Undo,
    /// Redo in the focused text field.
    Redo,
    /// Cut the selection.
    Cut,
    /// Copy the selection.
    Copy,
    /// Paste.
    Paste,
    /// Select everything in the focused field.
    SelectAll,
    /// Minimize the window.
    Minimize,
    /// Enter or leave full screen.
    FullScreen,
    /// Fill the whole display, past a camera notch, or stop.
    WholeScreen,
    /// Close the whole window.
    CloseWindow,
}

/// What a menu item does when chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuAction {
    /// A chrome command, sent to the window's controller.
    Chrome(Command),
    /// A standard item AppKit routes itself.
    System(SystemAction),
}

/// One menu item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarItem {
    /// Title the menu shows.
    pub title: String,
    /// What choosing it does.
    pub action: MenuAction,
    /// Key equivalent, lowercase. Empty for none.
    pub key: String,
    /// Modifiers held with the key.
    pub modifiers: Modifiers,
    /// Hidden items keep their key working without a visible entry.
    pub hidden: bool,
}

/// One entry in a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BarEntry {
    /// A choosable item.
    Item(BarItem),
    /// A separator line.
    Separator,
    /// A nested menu.
    Submenu(BarMenu),
}

/// A menu and its entries, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarMenu {
    /// Menu title.
    pub title: String,
    /// Entries, top to bottom.
    pub entries: Vec<BarEntry>,
}

impl BarMenu {
    fn new(title: &str, entries: Vec<BarEntry>) -> Self {
        Self {
            title: title.to_owned(),
            entries,
        }
    }
}

fn system(action: SystemAction, title: &str, key: &str, modifiers: Modifiers) -> BarEntry {
    BarEntry::Item(BarItem {
        title: title.to_owned(),
        action: MenuAction::System(action),
        key: key.to_owned(),
        modifiers,
        hidden: false,
    })
}

fn chrome(s: &Shortcut, hidden: bool) -> BarEntry {
    BarEntry::Item(BarItem {
        title: s.title.clone(),
        action: MenuAction::Chrome(s.command),
        key: s.key.clone(),
        modifiers: s.modifiers,
        hidden,
    })
}

/// The whole menu bar, left to right.
#[must_use]
pub fn menu_bar() -> Vec<BarMenu> {
    use Modifiers as M;
    use SystemAction as S;
    let keymap = active();
    let visible = keymap.menu_shortcuts();
    let alternates = keymap.alternates();
    // Visible items in table order, then the group's hidden alternates.
    let group = |g: MenuGroup| -> Vec<BarEntry> {
        let shown = visible.iter().filter(|s| s.group == g);
        let hidden = alternates.iter().filter(|s| s.group == g);
        shown
            .map(|s| chrome(s, false))
            .chain(hidden.map(|s| chrome(s, true)))
            .collect()
    };

    let mut app = vec![
        system(S::Settings, "Settings\u{2026}", ",", M::CMD),
        system(S::CheckForUpdates, "Check for updates\u{2026}", "", M::NONE),
    ];
    // Only once an update is ready. The app builds the menu bar again then.
    if crate::model::update::ready().is_some() {
        app.push(system(
            S::RestartToUpdate,
            crate::model::update::RESTART_MENU,
            "",
            M::NONE,
        ));
    }
    app.extend([
        system(S::Welcome, "Welcome to tandem", "", M::NONE),
        BarEntry::Separator,
        system(S::Hide, "Hide tandem", "h", M::CMD),
        BarEntry::Separator,
        system(S::Quit, "Quit tandem", "q", M::CMD),
    ]);
    // The command bar's text field needs these to cut, copy and paste.
    let mut edit = vec![
        system(S::Undo, "Undo", "z", M::CMD),
        system(S::Redo, "Redo", "z", M::CMD_SHIFT),
        system(S::Cut, "Cut", "x", M::CMD),
        system(S::Copy, "Copy", "c", M::CMD),
        system(S::Paste, "Paste", "v", M::CMD),
        system(S::SelectAll, "Select All", "a", M::CMD),
        BarEntry::Separator,
    ];
    edit.extend(group(MenuGroup::Edit));
    let mut view = group(MenuGroup::View);
    view.push(BarEntry::Separator);
    view.push(BarEntry::Submenu(BarMenu::new(
        "Developer",
        group(MenuGroup::Developer),
    )));
    let window = vec![
        system(S::Minimize, "Minimize", "m", M::CMD),
        system(S::FullScreen, "Enter Full Screen", "f", M::CMD_CTRL),
        system(S::WholeScreen, "Enter Whole Screen", "f", M::CMD_CTRL_SHIFT),
        system(S::CloseWindow, "Close Window", "w", M::CMD_SHIFT),
    ];

    vec![
        BarMenu::new("tandem", app),
        BarMenu::new("File", group(MenuGroup::File)),
        BarMenu::new("Edit", edit),
        BarMenu::new("View", view),
        BarMenu::new("Tab", group(MenuGroup::Tab)),
        BarMenu::new("Spaces", group(MenuGroup::Spaces)),
        BarMenu::new("History", group(MenuGroup::History)),
        BarMenu::new("Window", window),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::{
        DELETE_KEY, ESCAPE_KEY, F12_KEY, KeyBinding, Keymap, MACOS_SHORTCUTS, alternate_shortcuts,
        set_active, shortcuts,
    };
    use super::*;
    use crate::model::split::SplitCommand;

    /// Every item in the bar, with the title of the menu that holds it.
    fn items() -> Vec<(String, BarItem)> {
        fn walk(menu: &BarMenu, out: &mut Vec<(String, BarItem)>) {
            for entry in &menu.entries {
                match entry {
                    BarEntry::Item(item) => out.push((menu.title.clone(), item.clone())),
                    BarEntry::Submenu(sub) => walk(sub, out),
                    BarEntry::Separator => {}
                }
            }
        }
        let mut out = Vec::new();
        for menu in menu_bar() {
            walk(&menu, &mut out);
        }
        out
    }

    fn keyed() -> Vec<BarItem> {
        items()
            .into_iter()
            .map(|(_, item)| item)
            .filter(|item| !item.key.is_empty())
            .collect()
    }

    fn owner(key: &str, modifiers: Modifiers) -> Option<MenuAction> {
        keyed()
            .into_iter()
            .find(|i| i.modifiers == modifiers && i.key.eq_ignore_ascii_case(key))
            .map(|i| i.action)
    }

    fn menu_title(group: MenuGroup) -> &'static str {
        match group {
            MenuGroup::File => "File",
            MenuGroup::Edit => "Edit",
            MenuGroup::View => "View",
            MenuGroup::Tab => "Tab",
            MenuGroup::Spaces => "Spaces",
            MenuGroup::Developer => "Developer",
            MenuGroup::History => "History",
        }
    }

    /// The whole menu bar is one context: AppKit matches a key against every
    /// item, visible or hidden, so a key must belong to exactly one item.
    #[test]
    fn no_two_items_share_a_key() {
        let mut seen: HashMap<(String, Modifiers), Vec<String>> = HashMap::new();
        for item in keyed() {
            seen.entry((item.key.to_lowercase(), item.modifiers))
                .or_default()
                .push(item.title);
        }
        let clashes: Vec<_> = seen.into_iter().filter(|(_, v)| v.len() > 1).collect();
        assert!(clashes.is_empty(), "shared keys: {clashes:?}");
    }

    #[test]
    fn every_shortcut_is_one_visible_item_in_its_menu() {
        let all = items();
        for s in shortcuts() {
            let matches: Vec<_> = all
                .iter()
                .filter(|(_, i)| i.action == MenuAction::Chrome(s.command) && !i.hidden)
                .collect();
            assert_eq!(matches.len(), 1, "{:?} should show once", s.command);
            let (menu, item) = matches[0];
            assert_eq!(menu, menu_title(s.group), "{:?}", s.command);
            assert_eq!(item.title, s.title);
            assert_eq!(item.key, s.key, "{:?}", s.command);
            assert_eq!(item.modifiers, s.modifiers, "{:?}", s.command);
        }
    }

    #[test]
    fn every_alternate_is_a_hidden_item() {
        let all = items();
        for s in alternate_shortcuts() {
            let found = all.iter().any(|(menu, i)| {
                i.hidden
                    && i.action == MenuAction::Chrome(s.command)
                    && i.key == s.key
                    && i.modifiers == s.modifiers
                    && menu == menu_title(s.group)
            });
            assert!(found, "alternate {:?} {:?} missing", s.command, s.key);
        }
    }

    /// No chrome key lives only in the menu: each one is in the model table,
    /// so [`super::super::lookup`] and the menu agree.
    #[test]
    fn every_chrome_item_comes_from_the_table() {
        for item in keyed() {
            if let MenuAction::Chrome(command) = item.action {
                assert_eq!(
                    super::super::lookup(&item.key, item.modifiers),
                    Some(command),
                    "{}",
                    item.title
                );
            }
        }
    }

    /// Shortcuts every Mac user expects. They must keep these meanings.
    #[test]
    fn standard_mac_shortcuts_keep_their_meaning() {
        use Command as C;
        use MenuAction::{Chrome, System};
        use Modifiers as M;
        use SystemAction as S;
        let expected = [
            ("q", M::CMD, System(S::Quit)),
            ("h", M::CMD, System(S::Hide)),
            (",", M::CMD, System(S::Settings)),
            ("w", M::CMD, Chrome(C::CloseTab)),
            ("w", M::CMD_SHIFT, System(S::CloseWindow)),
            ("t", M::CMD, Chrome(C::NewTab)),
            ("t", M::CMD_SHIFT, Chrome(C::ReopenClosedTab)),
            ("n", M::CMD, Chrome(C::NewWindow)),
            ("l", M::CMD, Chrome(C::EditUrl)),
            ("c", M::CMD, System(S::Copy)),
            ("v", M::CMD, System(S::Paste)),
            ("x", M::CMD, System(S::Cut)),
            ("z", M::CMD, System(S::Undo)),
            ("z", M::CMD_SHIFT, System(S::Redo)),
            ("a", M::CMD, System(S::SelectAll)),
            ("f", M::CMD, Chrome(C::Find)),
            ("g", M::CMD, Chrome(C::FindNext)),
            ("r", M::CMD, Chrome(C::Reload)),
            ("p", M::CMD, Chrome(C::Print)),
            ("m", M::CMD, System(S::Minimize)),
            ("f", M::CMD_CTRL, System(S::FullScreen)),
            ("f", M::CMD_CTRL_SHIFT, System(S::WholeScreen)),
            ("[", M::CMD, Chrome(C::Back)),
            ("]", M::CMD, Chrome(C::Forward)),
        ];
        for (key, modifiers, action) in expected {
            assert_eq!(owner(key, modifiers), Some(action), "{modifiers:?} {key}");
        }
    }

    /// Keys macOS or the window server takes first. Binding them would do
    /// nothing at best, so nothing in the menu bar may claim them.
    #[test]
    fn system_reserved_keys_stay_free() {
        for (key, modifiers, what) in MACOS_SHORTCUTS {
            assert_eq!(
                owner(key, *modifiers),
                None,
                "{what}: {modifiers:?} {key:?}"
            );
        }
    }

    /// A moved key shows on its item, and a removed one leaves the item in its
    /// menu with no key.
    #[test]
    fn the_bar_follows_the_active_keymap() {
        let mut k = Keymap::default();
        k.assign(Command::DuplicateTab, KeyBinding::new("d", Modifiers::CMD));
        k.assign(
            Command::RenameSpace,
            KeyBinding::new("r", Modifiers::CTRL_SHIFT),
        );
        set_active(k);
        let all = items();
        set_active(Keymap::default());
        let find = |c: Command| {
            all.iter()
                .find(|(_, i)| i.action == MenuAction::Chrome(c))
                .cloned()
        };
        let dup = find(Command::DuplicateTab).map(|(_, i)| (i.key, i.modifiers));
        assert_eq!(dup, Some(("d".to_owned(), Modifiers::CMD)));
        let pin = find(Command::TogglePin).map(|(m, i)| (m, i.key));
        assert_eq!(pin, Some(("Tab".to_owned(), String::new())));
        let rename = find(Command::RenameSpace).map(|(m, i)| (m, i.key));
        assert_eq!(rename, Some(("Spaces".to_owned(), "r".to_owned())));
    }

    /// AppKit reads an uppercase key equivalent as needing Shift, so the
    /// table spells every key in lowercase and says Shift in the modifiers.
    #[test]
    fn keys_are_lowercase() {
        for item in keyed() {
            assert_eq!(item.key, item.key.to_lowercase(), "{}", item.title);
        }
    }

    /// A bare key would steal typing from the page. Escape is one exception, and
    /// it only closes the find bar. F12 is the other: it types nothing, and opens
    /// developer tools as in Chrome.
    #[test]
    fn only_escape_and_f12_go_without_a_modifier() {
        for item in keyed() {
            if item.modifiers == Modifiers::NONE && item.key == F12_KEY {
                assert_eq!(item.action, MenuAction::Chrome(Command::DevTools));
                continue;
            }
            if item.modifiers == Modifiers::NONE {
                assert_eq!(item.key, ESCAPE_KEY, "{}", item.title);
                assert_eq!(item.action, MenuAction::Chrome(Command::CloseFind));
            }
            let m = item.modifiers;
            if !m.command && !m.control && item.key != ESCAPE_KEY {
                panic!("{} needs Command or Control", item.title);
            }
        }
    }

    #[test]
    fn every_system_action_appears_once() {
        use SystemAction as S;
        let all = items();
        for action in [
            S::Settings,
            S::Welcome,
            S::Hide,
            S::Quit,
            S::Undo,
            S::Redo,
            S::Cut,
            S::Copy,
            S::Paste,
            S::SelectAll,
            S::Minimize,
            S::FullScreen,
            S::WholeScreen,
            S::CloseWindow,
        ] {
            let n = all
                .iter()
                .filter(|(_, i)| i.action == MenuAction::System(action))
                .count();
            assert_eq!(n, 1, "{action:?}");
        }
    }

    #[test]
    fn visible_titles_are_unique() {
        let mut seen = HashMap::new();
        for (menu, item) in items() {
            if item.hidden {
                continue;
            }
            let previous = seen.insert(item.title.clone(), menu.clone());
            assert!(previous.is_none(), "{} shows twice", item.title);
        }
    }

    #[test]
    fn delete_and_split_keys_sit_where_expected() {
        assert_eq!(
            owner(DELETE_KEY, Modifiers::CMD_SHIFT),
            Some(MenuAction::Chrome(Command::ClearBrowsingData))
        );
        assert_eq!(
            owner("s", Modifiers::CMD_OPTION),
            Some(MenuAction::Chrome(Command::Split(SplitCommand::Toggle)))
        );
    }
}
