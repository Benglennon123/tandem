//! Chrome commands and their keyboard shortcuts.
//!
//! The AppKit layer builds the menu bar from [`menu_bar`], which reads
//! [`shortcuts`], so every shortcut is also discoverable in a menu. Menu items
//! carry a command as an integer tag.
//!
//! tandem ships the keys in [`default_shortcuts`]. The human can move any action's
//! key in Settings: [`Keymap`] holds those changes, [`clash`] says what a new key
//! would collide with, and [`ShortcutEditor`] runs the recording. The keymap in
//! use, [`active`], feeds the menu bar, [`lookup`] and every label, so they agree.

mod binding;
mod clash;
mod command;
mod command_name;
mod defaults;
mod editor;
mod keymap;
mod menu_bar;

pub use self::binding::{
    FORWARD_DELETE_KEY, KeyBinding, LEFT_KEY, RETURN_KEY, RIGHT_KEY, SPACE_KEY,
};
pub use self::clash::{Clash, MACOS_SHORTCUTS, clash};
pub use self::command::Command;
pub use self::defaults::{Action, actions, default_alternates, default_shortcuts};
pub use self::editor::{EditorNote, NoteKind, ShortcutEditor};
pub use self::keymap::{Keymap, active, set_active};
pub use self::menu_bar::{BarEntry, BarItem, BarMenu, MenuAction, SystemAction, menu_bar};

/// Modifier keys held with a shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    /// Command key.
    pub command: bool,
    /// Shift key.
    pub shift: bool,
    /// Control key.
    pub control: bool,
    /// Option key.
    pub option: bool,
}

impl Modifiers {
    /// No modifiers.
    pub const NONE: Self = Self {
        command: false,
        shift: false,
        control: false,
        option: false,
    };
    /// Command alone.
    pub const CMD: Self = Self {
        command: true,
        shift: false,
        control: false,
        option: false,
    };
    /// Command and Shift.
    pub const CMD_SHIFT: Self = Self {
        command: true,
        shift: true,
        control: false,
        option: false,
    };
    /// Control alone.
    pub const CTRL: Self = Self {
        command: false,
        shift: false,
        control: true,
        option: false,
    };
    /// Option and Command.
    pub const CMD_OPTION: Self = Self {
        command: true,
        shift: false,
        control: false,
        option: true,
    };
    /// Control and Shift.
    pub const CTRL_SHIFT: Self = Self {
        command: false,
        shift: true,
        control: true,
        option: false,
    };
}

/// Which menu a shortcut appears in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuGroup {
    /// File menu: tab lifecycle.
    File,
    /// Edit menu: find in page.
    Edit,
    /// View menu: sidebar and command bar.
    View,
    /// Tab menu: moving between tabs.
    Tab,
    /// Spaces menu.
    Spaces,
    /// The Developer submenu of the View menu.
    Developer,
    /// History menu: back, forward and pages seen.
    History,
    /// Window menu: downloads, beside the standard window items.
    Window,
}

/// The Tab key, as AppKit spells it in key equivalents.
pub const TAB_KEY: &str = "\t";

/// The Escape key, as AppKit spells it in key equivalents.
pub const ESCAPE_KEY: &str = "\u{1b}";
/// The Delete key, as AppKit spells it in key equivalents.
pub const DELETE_KEY: &str = "\u{8}";
/// The up arrow, as AppKit spells it in key equivalents.
pub const UP_KEY: &str = "\u{f700}";
/// The down arrow, as AppKit spells it in key equivalents.
pub const DOWN_KEY: &str = "\u{f701}";
/// F6, as AppKit spells it in key equivalents (`NSF6FunctionKey`).
pub const F6_KEY: &str = "\u{f709}";
/// F12, as AppKit spells it in key equivalents (`NSF12FunctionKey`).
pub const F12_KEY: &str = "\u{f70f}";

/// One shortcut and the menu item that carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// What it does.
    pub command: Command,
    /// Key equivalent, lowercase.
    pub key: String,
    /// Modifiers held with the key.
    pub modifiers: Modifiers,
    /// Menu item title.
    pub title: String,
    /// Menu it appears in.
    pub group: MenuGroup,
}

impl Shortcut {
    /// Its key and modifiers.
    #[must_use]
    pub fn binding(&self) -> KeyBinding {
        KeyBinding::new(&self.key, self.modifiers)
    }
}

pub(super) fn shortcut(
    command: Command,
    key: &str,
    modifiers: Modifiers,
    title: &str,
    group: MenuGroup,
) -> Shortcut {
    Shortcut {
        command,
        key: key.to_owned(),
        modifiers,
        title: title.to_owned(),
        group,
    }
}

/// Every chrome shortcut in use, in menu order: the defaults with the human's
/// changes from the active [`Keymap`]. Actions without a key are left out.
#[must_use]
pub fn shortcuts() -> Vec<Shortcut> {
    active().shortcuts()
}

/// Extra key equivalents for commands that already have a menu item, such as
/// ⌘+ for zoom in. The menu keeps them as hidden items. An action the human
/// gave its own key loses its alternates.
#[must_use]
pub fn alternate_shortcuts() -> Vec<Shortcut> {
    active().alternates()
}

/// Finds the command bound to a key and modifiers.
#[must_use]
pub fn lookup(key: &str, modifiers: Modifiers) -> Option<Command> {
    shortcuts()
        .into_iter()
        .chain(alternate_shortcuts())
        .find(|s| s.modifiers == modifiers && s.key.eq_ignore_ascii_case(key))
        .map(|s| s.command)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn tags_round_trip() {
        for s in shortcuts().into_iter().chain(alternate_shortcuts()) {
            assert_eq!(Command::from_tag(s.command.tag()), Some(s.command));
        }
        assert_eq!(Command::from_tag(0), None);
        assert_eq!(Command::from_tag(110), None);
    }

    #[test]
    fn standard_bindings() {
        assert_eq!(lookup("t", Modifiers::CMD), Some(Command::NewTab));
        assert_eq!(lookup("l", Modifiers::CMD), Some(Command::EditUrl));
        assert_eq!(lookup("w", Modifiers::CMD), Some(Command::CloseTab));
        assert_eq!(
            lookup("T", Modifiers::CMD_SHIFT),
            Some(Command::ReopenClosedTab)
        );
        assert_eq!(lookup("b", Modifiers::CMD), Some(Command::ToggleCompact));
        assert_eq!(lookup("s", Modifiers::CMD), Some(Command::ToggleCompact));
        assert_eq!(lookup(TAB_KEY, Modifiers::CTRL), Some(Command::RecentTab));
        assert_eq!(
            lookup(TAB_KEY, Modifiers::CTRL_SHIFT),
            Some(Command::RecentTabForward)
        );
        assert_eq!(
            lookup(DOWN_KEY, Modifiers::CMD_OPTION),
            Some(Command::NextTab)
        );
        assert_eq!(
            lookup(UP_KEY, Modifiers::CMD_OPTION),
            Some(Command::PreviousTab)
        );
        assert_eq!(
            lookup("D", Modifiers::CMD_SHIFT),
            Some(Command::DuplicateTab)
        );
        assert_eq!(lookup("3", Modifiers::CMD), Some(Command::SelectTab(3)));
        assert_eq!(lookup("3", Modifiers::CTRL), Some(Command::SelectSpace(3)));
        assert_eq!(lookup("r", Modifiers::CMD), Some(Command::Reload));
        assert_eq!(lookup("[", Modifiers::CMD), Some(Command::Back));
        assert_eq!(lookup("]", Modifiers::CMD), Some(Command::Forward));
        assert_eq!(lookup("f", Modifiers::CMD), Some(Command::Find));
        assert_eq!(lookup("g", Modifiers::CMD), Some(Command::FindNext));
        assert_eq!(
            lookup("G", Modifiers::CMD_SHIFT),
            Some(Command::FindPrevious)
        );
        assert_eq!(
            lookup(ESCAPE_KEY, Modifiers::NONE),
            Some(Command::CloseFind)
        );
        assert_eq!(lookup("y", Modifiers::CMD), Some(Command::ShowHistory));
        assert_eq!(
            lookup(DELETE_KEY, Modifiers::CMD_SHIFT),
            Some(Command::ClearBrowsingData)
        );
        assert_eq!(lookup("n", Modifiers::CMD), Some(Command::NewWindow));
        assert_eq!(
            lookup("N", Modifiers::CMD_SHIFT),
            Some(Command::NewPrivateWindow)
        );
        assert_eq!(lookup("C", Modifiers::CMD_SHIFT), Some(Command::CopyUrl));
        assert_eq!(
            lookup("c", Modifiers::CMD_SHIFT_OPTION),
            Some(Command::CopyMarkdownUrl)
        );
        assert_eq!(lookup("x", Modifiers::CMD), None);
    }

    #[test]
    fn page_tool_bindings() {
        assert_eq!(lookup("=", Modifiers::CMD), Some(Command::ZoomIn));
        assert_eq!(lookup("+", Modifiers::CMD), Some(Command::ZoomIn));
        assert_eq!(lookup("-", Modifiers::CMD), Some(Command::ZoomOut));
        assert_eq!(lookup("0", Modifiers::CMD), Some(Command::ZoomReset));
        assert_eq!(lookup("p", Modifiers::CMD), Some(Command::Print));
        assert_eq!(lookup("p", Modifiers::CMD_SHIFT), Some(Command::SavePdf));
        assert_eq!(lookup("i", Modifiers::CMD_OPTION), Some(Command::DevTools));
        assert_eq!(
            lookup("j", Modifiers::CMD_OPTION),
            Some(Command::DevConsole)
        );
        assert_eq!(lookup(F12_KEY, Modifiers::NONE), Some(Command::DevTools));
        for c in [Command::ZoomIn, Command::Print, Command::DevConsole] {
            assert!(c.is_page_command());
        }
    }

    #[test]
    fn alternates_point_at_visible_commands() {
        let visible: HashSet<_> = shortcuts().into_iter().map(|s| s.command).collect();
        for alt in alternate_shortcuts() {
            assert!(visible.contains(&alt.command));
        }
    }
}
