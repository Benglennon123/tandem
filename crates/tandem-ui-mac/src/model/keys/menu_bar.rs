//! The menu bar's layout: every menu, item and key equivalent, as plain data.
//!
//! The AppKit layer renders this as it stands, so the keys a menu shows and the
//! keys that work come from one table: the active [`super::Keymap`] for chrome
//! commands, plus the standard Mac items AppKit handles itself. After the human
//! changes a shortcut, the AppKit layer builds the bar again from here.

use super::{Command, MenuGroup, Modifiers, Shortcut, active};
use crate::model::split::SplitCommand;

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
    /// Show the standard About panel, with the version.
    About,
    /// Open settings. The app delegate answers it.
    Settings,
    /// Check for a new version now. The app delegate answers it, and hides it in
    /// builds that cannot update.
    CheckForUpdates,
    /// Restart into a new version that has downloaded. The app delegate answers it.
    /// The menu has it only once an update is ready.
    RestartToUpdate,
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
    /// Open the Send feedback window. The app delegate answers it.
    SendFeedback,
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

/// Joins sections with a separator between those that show something.
fn sections(parts: Vec<Vec<BarEntry>>) -> Vec<BarEntry> {
    let mut out = Vec::new();
    for part in parts.into_iter().filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push(BarEntry::Separator);
        }
        out.extend(part);
    }
    out
}

/// The chrome shortcuts in use, laid out into menus.
struct Layout {
    visible: Vec<Shortcut>,
    alternates: Vec<Shortcut>,
}

impl Layout {
    /// The visible items for `commands`, in that order. An action with no item,
    /// such as one shipped without a key the human never gave one, is skipped.
    fn items(&self, commands: &[Command]) -> Vec<BarEntry> {
        commands
            .iter()
            .filter_map(|c| self.visible.iter().find(|s| s.command == *c))
            .map(|s| chrome(s, false))
            .collect()
    }

    /// `entries`, then every other action of `group` and its alternates as
    /// hidden items, so their keys work without crowding the menu. Tab 1 to 9
    /// and Space 1 to 9 live here: they are found in Settings, not by reading.
    fn finish(&self, group: MenuGroup, mut entries: Vec<BarEntry>) -> Vec<BarEntry> {
        let shown: Vec<Command> = entries
            .iter()
            .filter_map(|e| match e {
                BarEntry::Item(BarItem {
                    action: MenuAction::Chrome(c),
                    ..
                }) => Some(*c),
                _ => None,
            })
            .collect();
        let rest = self
            .visible
            .iter()
            .filter(|s| s.group == group && !shown.contains(&s.command));
        let alternates = self.alternates.iter().filter(|s| s.group == group);
        entries.extend(rest.chain(alternates).map(|s| chrome(s, true)));
        entries
    }
}

/// The whole menu bar, left to right. Each menu shows only what a person
/// reaches for. Everything else keeps its key on a hidden item.
#[must_use]
pub fn menu_bar() -> Vec<BarMenu> {
    use Command as C;
    use MenuGroup as G;
    use Modifiers as M;
    use SystemAction as S;
    let keymap = active();
    let l = Layout {
        visible: keymap.menu_shortcuts(),
        alternates: keymap.alternates(),
    };

    let mut settings = vec![
        system(S::Settings, "Settings\u{2026}", ",", M::CMD),
        system(S::CheckForUpdates, "Check for updates\u{2026}", "", M::NONE),
    ];
    // Only once an update is ready. The app builds the menu bar again then.
    if crate::model::update::ready().is_some() {
        settings.push(system(
            S::RestartToUpdate,
            crate::model::update::RESTART_MENU,
            "",
            M::NONE,
        ));
    }
    let app = sections(vec![
        vec![system(S::About, "About tandem", "", M::NONE)],
        settings,
        vec![system(S::Hide, "Hide tandem", "h", M::CMD)],
        vec![system(S::Quit, "Quit tandem", "q", M::CMD)],
    ]);

    let file = sections(vec![
        l.items(&[C::NewTab, C::NewWindow, C::NewPrivateWindow]),
        l.items(&[C::EditUrl, C::ReopenClosedTab]),
        [
            l.items(&[C::CloseTab]),
            vec![system(S::CloseWindow, "Close window", "w", M::CMD_SHIFT)],
        ]
        .concat(),
        l.items(&[C::SavePdf, C::Print]),
    ]);

    // The command bar's text field needs these to cut, copy and paste.
    let edit = sections(vec![
        vec![
            system(S::Undo, "Undo", "z", M::CMD),
            system(S::Redo, "Redo", "z", M::CMD_SHIFT),
        ],
        vec![
            system(S::Cut, "Cut", "x", M::CMD),
            system(S::Copy, "Copy", "c", M::CMD),
            system(S::Paste, "Paste", "v", M::CMD),
            system(S::SelectAll, "Select all", "a", M::CMD),
        ],
        l.items(&[C::CopyUrl, C::CopyMarkdownUrl]),
        l.items(&[C::Find, C::FindNext, C::FindPrevious]),
    ]);

    let mut view = sections(vec![
        l.items(&[
            C::ToggleCompact,
            C::OpenAgents,
            C::ToggleAgentPanel,
            C::TogglePanel,
            C::FocusSidebar,
        ]),
        l.items(&[C::Reload, C::Stop]),
        l.items(&[C::ZoomIn, C::ZoomOut, C::ZoomReset]),
    ]);
    view.push(BarEntry::Separator);
    view.push(BarEntry::Submenu(BarMenu::new(
        "Developer",
        l.finish(G::Developer, l.items(&[C::DevTools, C::DevConsole])),
    )));

    let history = sections(vec![
        l.items(&[C::Back, C::Forward]),
        l.items(&[C::ShowHistory, C::ShowClosedTabs]),
        l.items(&[C::ClearBrowsingData]),
    ]);

    let tab = sections(vec![
        l.items(&[C::NextTab, C::PreviousTab, C::RecentTab]),
        l.items(&[
            C::TogglePin,
            C::DuplicateTab,
            C::ToggleMute,
            C::ToggleEssential,
        ]),
        l.items(&[
            C::Split(SplitCommand::Toggle),
            C::Split(SplitCommand::FocusOther),
            C::Split(SplitCommand::Swap),
        ]),
    ]);

    let spaces = sections(vec![
        l.items(&[C::NewSpace, C::RenameSpace]),
        l.items(&[C::NextSpace, C::PreviousSpace]),
    ]);

    let window = sections(vec![
        vec![
            system(S::Minimize, "Minimize", "m", M::CMD),
            system(S::FullScreen, "Enter full screen", "f", M::CMD_CTRL),
            system(S::WholeScreen, "Enter whole screen", "f", M::CMD_CTRL_SHIFT),
        ],
        l.items(&[C::ShowDownloads]),
    ]);

    vec![
        BarMenu::new("tandem", app),
        BarMenu::new("File", l.finish(G::File, file)),
        BarMenu::new("Edit", l.finish(G::Edit, edit)),
        BarMenu::new("View", l.finish(G::View, view)),
        BarMenu::new("History", l.finish(G::History, history)),
        BarMenu::new("Tab", l.finish(G::Tab, tab)),
        BarMenu::new("Spaces", l.finish(G::Spaces, spaces)),
        BarMenu::new("Window", l.finish(G::Window, window)),
        BarMenu::new(
            "Help",
            vec![system(
                S::SendFeedback,
                crate::model::feedback::MENU,
                "",
                M::NONE,
            )],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::{
        DELETE_KEY, ESCAPE_KEY, F6_KEY, F12_KEY, KeyBinding, Keymap, MACOS_SHORTCUTS,
        alternate_shortcuts, set_active, shortcuts,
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
            MenuGroup::Window => "Window",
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
    fn every_shortcut_is_one_item_in_its_menu() {
        let all = items();
        for s in shortcuts() {
            let matches: Vec<_> = all
                .iter()
                .filter(|(_, i)| i.action == MenuAction::Chrome(s.command) && i.key == s.key)
                .collect();
            assert_eq!(matches.len(), 1, "{:?} should be there once", s.command);
            let (menu, item) = matches[0];
            assert_eq!(menu, menu_title(s.group), "{:?}", s.command);
            assert_eq!(item.title, s.title);
            assert_eq!(item.modifiers, s.modifiers, "{:?}", s.command);
        }
    }

    /// Only these keep their key without a visible item. Anything new must be
    /// placed in a menu on purpose, or added here on purpose.
    #[test]
    fn only_numbered_and_reverse_items_hide() {
        let alternates: Vec<_> = alternate_shortcuts()
            .into_iter()
            .map(|s| (s.command, s.key))
            .collect();
        for (_, item) in items() {
            let MenuAction::Chrome(command) = item.action else {
                assert!(!item.hidden, "{}", item.title);
                continue;
            };
            if !item.hidden || alternates.contains(&(command, item.key.clone())) {
                continue;
            }
            assert!(
                matches!(
                    command,
                    Command::SelectTab(_)
                        | Command::SelectSpace(_)
                        | Command::CloseFind
                        | Command::RecentTabForward
                ),
                "{} is hidden",
                item.title
            );
        }
    }

    #[test]
    fn no_welcome_and_no_numbered_rows_in_sight() {
        let shown: Vec<String> = items()
            .into_iter()
            .filter(|(_, i)| !i.hidden)
            .map(|(_, i)| i.title)
            .collect();
        for gone in ["Welcome to tandem", "Tab 1", "Space 1", "Close find bar"] {
            assert!(!shown.iter().any(|t| t == gone), "{gone} shows");
        }
    }

    /// No menu starts or ends with a separator, or shows two in a row.
    #[test]
    fn separators_only_between_items() {
        fn check(menu: &BarMenu) {
            let shown: Vec<&BarEntry> = menu
                .entries
                .iter()
                .filter(|e| !matches!(e, BarEntry::Item(i) if i.hidden))
                .collect();
            let sep = |e: Option<&&BarEntry>| matches!(e, Some(BarEntry::Separator));
            assert!(!sep(shown.first()), "{} starts with one", menu.title);
            assert!(!sep(shown.last()), "{} ends with one", menu.title);
            for pair in shown.windows(2) {
                let both = matches!(pair, [BarEntry::Separator, BarEntry::Separator]);
                assert!(!both, "{} doubles one", menu.title);
            }
            for e in &menu.entries {
                if let BarEntry::Submenu(sub) = e {
                    check(sub);
                }
            }
        }
        for menu in menu_bar() {
            check(&menu);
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
    /// it only closes the find bar. F12 and F6 type nothing: F12 opens developer
    /// tools as in Chrome, and F6 moves the keys into the sidebar.
    #[test]
    fn only_escape_and_function_keys_go_without_a_modifier() {
        for item in keyed() {
            if item.modifiers == Modifiers::NONE && item.key == F12_KEY {
                assert_eq!(item.action, MenuAction::Chrome(Command::DevTools));
                continue;
            }
            if item.modifiers == Modifiers::NONE && item.key == F6_KEY {
                assert_eq!(item.action, MenuAction::Chrome(Command::FocusSidebar));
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
            S::About,
            S::Settings,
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
            S::SendFeedback,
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
