//! The shortcuts pane of Settings: every action in groups, with its key now,
//! and where each row sits. The AppKit layer in `mac::settings::shortcuts` draws
//! it.

use super::keys::{Command, Keymap, MenuGroup, actions};
use crate::tokens::{space, text};

/// Height of one action's row, with its key button.
pub const ROW_HEIGHT: f64 = 28.0;
/// Space under each row.
const ROW_GAP: f64 = space::S4;
/// Space above a group's header, after the first.
const GROUP_GAP: f64 = space::S24;
/// Space between a group's header and its first row.
const HEADER_GAP: f64 = space::S8;
/// Height of the line of buttons under a question, Replace and Cancel.
pub const NOTE_BUTTONS: f64 = 28.0;

/// The groups in the order the pane lists them: the menu bar's order.
const ORDER: [MenuGroup; 8] = [
    MenuGroup::File,
    MenuGroup::Edit,
    MenuGroup::View,
    MenuGroup::Developer,
    MenuGroup::History,
    MenuGroup::Tab,
    MenuGroup::Spaces,
    MenuGroup::Window,
];

/// One action's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutRow {
    /// The action.
    pub command: Command,
    /// Its name, in sentence case.
    pub name: String,
    /// Its key as the menu shows it, such as "⇧⌘T". `None` when it has none.
    pub keys: Option<String>,
    /// True when it differs from the default, so it can be reset.
    pub changed: bool,
}

/// A group of rows under a header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutGroup {
    /// The header, as the menu bar names it.
    pub title: &'static str,
    /// Its actions, in menu order.
    pub rows: Vec<ShortcutRow>,
}

/// A menu group's header.
#[must_use]
pub fn group_title(group: MenuGroup) -> &'static str {
    match group {
        MenuGroup::File => "File",
        MenuGroup::Edit => "Edit",
        MenuGroup::View => "View",
        MenuGroup::Developer => "Developer",
        MenuGroup::Tab => "Tab",
        MenuGroup::Spaces => "Spaces",
        MenuGroup::History => "History",
        MenuGroup::Window => "Window",
    }
}

/// Every action, in groups, as `keymap` has them.
#[must_use]
pub fn groups(keymap: &Keymap) -> Vec<ShortcutGroup> {
    let all = actions();
    ORDER
        .iter()
        .map(|group| ShortcutGroup {
            title: group_title(*group),
            rows: all
                .iter()
                .filter(|a| a.group == *group)
                .map(|a| ShortcutRow {
                    command: a.command,
                    name: sentence_case(&a.title),
                    keys: keymap.binding(a.command).map(|b| b.label()),
                    changed: keymap.is_changed(a.command),
                })
                .collect(),
        })
        .filter(|g| !g.rows.is_empty())
        .collect()
}

/// An action's name in sentence case, as Settings shows it.
#[must_use]
pub fn action_name(command: Command) -> String {
    actions()
        .into_iter()
        .find(|a| a.command == command)
        .map_or_else(
            || command.name().replace('_', " "),
            |a| sentence_case(&a.title),
        )
}

/// A menu title in sentence case: "Reopen Closed Tab" becomes "Reopen closed
/// tab". Words with a capital inside, such as "URL" or "JavaScript", and the
/// names Essentials and Markdown keep theirs.
#[must_use]
pub fn sentence_case(title: &str) -> String {
    const NAMES: [&str; 2] = ["Essentials", "Markdown"];
    title
        .split(' ')
        .enumerate()
        .map(|(i, word)| {
            let mut chars = word.chars();
            let plain =
                chars.next().is_some_and(char::is_uppercase) && chars.all(|c| !c.is_uppercase());
            if i == 0 || !plain || NAMES.iter().any(|n| word.starts_with(n)) {
                word.to_owned()
            } else {
                word.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where each part of the pane sits, top down, from y = 0.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortcutsLayout {
    /// Each group's header: its index and y.
    pub headers: Vec<(usize, f64)>,
    /// Each row: its action and y.
    pub rows: Vec<(Command, f64)>,
    /// The note under the action being recorded, and its y.
    pub note: Option<f64>,
    /// The whole pane's height.
    pub height: f64,
}

impl ShortcutsLayout {
    /// Lays out `groups` from `top`. `note` is the action whose row has a note
    /// under it, with the note's height, including its buttons when it asks.
    #[must_use]
    pub fn new(groups: &[ShortcutGroup], top: f64, note: Option<(Command, f64)>) -> Self {
        let mut y = top;
        let mut headers = Vec::new();
        let mut rows = Vec::new();
        let mut note_y = None;
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                y += GROUP_GAP;
            }
            headers.push((i, y));
            y += text::CAPTION.line + HEADER_GAP;
            for row in &group.rows {
                rows.push((row.command, y));
                y += ROW_HEIGHT;
                if let Some((command, height)) = note
                    && command == row.command
                {
                    note_y = Some(y + space::S4);
                    y += height + space::S8;
                }
                y += ROW_GAP;
            }
        }
        Self {
            headers,
            rows,
            note: note_y,
            height: y,
        }
    }

    /// The y of an action's row.
    #[must_use]
    pub fn row(&self, command: Command) -> Option<f64> {
        self.rows
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, y)| *y)
    }
}

#[cfg(test)]
mod tests {
    use super::super::keys::{KeyBinding, Modifiers};
    use super::*;

    #[test]
    fn every_action_is_listed_once() {
        let listed: Vec<Command> = groups(&Keymap::default())
            .iter()
            .flat_map(|g| g.rows.iter().map(|r| r.command))
            .collect();
        assert_eq!(listed.len(), actions().len());
        for a in actions() {
            assert!(listed.contains(&a.command), "{:?}", a.command);
        }
    }

    #[test]
    fn rows_show_the_keys_in_use() {
        let mut k = Keymap::default();
        k.assign(Command::DuplicateTab, KeyBinding::new("d", Modifiers::CMD));
        let rows: Vec<ShortcutRow> = groups(&k).into_iter().flat_map(|g| g.rows).collect();
        let row = |c| rows.iter().find(|r| r.command == c).cloned();
        let dup = row(Command::DuplicateTab);
        assert_eq!(dup.as_ref().and_then(|r| r.keys.as_deref()), Some("⌘D"));
        assert_eq!(dup.map(|r| r.changed), Some(true));
        let pin = row(Command::TogglePin);
        assert_eq!(pin.as_ref().map(|r| r.keys.clone()), Some(None));
        assert_eq!(pin.map(|r| r.changed), Some(true));
        let new_tab = row(Command::NewTab);
        assert_eq!(
            new_tab.map(|r| (r.keys, r.changed)),
            Some((Some("⌘T".into()), false))
        );
        let rename = row(Command::RenameSpace);
        assert_eq!(rename.map(|r| (r.keys, r.changed)), Some((None, false)));
    }

    #[test]
    fn names_are_sentence_case() {
        assert_eq!(sentence_case("Reopen Closed Tab"), "Reopen closed tab");
        assert_eq!(sentence_case("Copy URL"), "Copy URL");
        assert_eq!(sentence_case("JavaScript console"), "JavaScript console");
        assert_eq!(sentence_case("Save as PDF\u{2026}"), "Save as PDF\u{2026}");
        assert_eq!(
            sentence_case("Add to or Remove from Essentials"),
            "Add to or remove from Essentials"
        );
        assert_eq!(sentence_case("Copy Markdown link"), "Copy Markdown link");
        assert_eq!(action_name(Command::SelectTab(9)), "Last tab");
        for g in groups(&Keymap::default()) {
            for r in g.rows {
                assert!(!r.name.contains('!'), "{}", r.name);
            }
        }
    }

    #[test]
    fn groups_follow_the_menu_bar() {
        let titles: Vec<&str> = groups(&Keymap::default()).iter().map(|g| g.title).collect();
        assert_eq!(
            titles,
            [
                "File",
                "Edit",
                "View",
                "Developer",
                "History",
                "Tab",
                "Spaces",
                "Window"
            ]
        );
    }

    #[test]
    fn rows_stack_and_a_note_opens_room() {
        let g = groups(&Keymap::default());
        let plain = ShortcutsLayout::new(&g, 40.0, None);
        assert_eq!(plain.headers.first().map(|h| h.1), Some(40.0));
        assert_eq!(plain.rows.len(), actions().len());
        assert!(plain.rows.windows(2).all(|w| w[1].1 >= w[0].1 + ROW_HEIGHT));
        assert_eq!(plain.note, None);

        let with = ShortcutsLayout::new(&g, 40.0, Some((Command::TogglePin, 50.0)));
        let pin = with.row(Command::TogglePin).unwrap_or_default();
        let note = with.note.unwrap_or_default();
        assert!(note >= pin + ROW_HEIGHT);
        let after = with
            .rows
            .iter()
            .skip_while(|(c, _)| *c != Command::TogglePin)
            .nth(1)
            .map(|r| r.1)
            .unwrap_or_default();
        assert!(after >= note + 50.0);
        assert!(with.height > plain.height + 50.0);
        // Rows above the note stay put.
        assert_eq!(with.row(Command::NewTab), plain.row(Command::NewTab));
    }
}
