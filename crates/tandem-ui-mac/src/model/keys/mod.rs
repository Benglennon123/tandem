//! Chrome commands and their keyboard shortcuts.
//!
//! The AppKit layer builds the menu bar from [`shortcuts`], so every shortcut is
//! also discoverable in a menu. Menu items carry a command as an integer tag.

mod command;
mod command_name;

pub use self::command::Command;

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
    /// History menu.
    History,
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

/// Every chrome shortcut, in menu order.
#[must_use]
pub fn shortcuts() -> Vec<Shortcut> {
    use Command as C;
    use MenuGroup as G;
    use Modifiers as M;
    let mut all = vec![
        shortcut(C::NewTab, "t", M::CMD, "New Tab", G::File),
        shortcut(C::NewWindow, "n", M::CMD, "New Window", G::File),
        shortcut(
            C::NewPrivateWindow,
            "n",
            M::CMD_SHIFT,
            "New Private Window",
            G::File,
        ),
        shortcut(C::EditUrl, "l", M::CMD, "Open Location", G::File),
        shortcut(C::CloseTab, "w", M::CMD, "Close Tab", G::File),
        shortcut(
            C::ReopenClosedTab,
            "t",
            M::CMD_SHIFT,
            "Reopen Closed Tab",
            G::File,
        ),
        shortcut(C::Find, "f", M::CMD, "Find\u{2026}", G::Edit),
        shortcut(C::FindNext, "g", M::CMD, "Find Next", G::Edit),
        shortcut(C::FindPrevious, "g", M::CMD_SHIFT, "Find Previous", G::Edit),
        shortcut(C::CloseFind, ESCAPE_KEY, M::NONE, "Close Find Bar", G::Edit),
        shortcut(C::CopyUrl, "c", M::CMD_SHIFT, "Copy URL", G::Edit),
        super::link::copy_markdown_shortcut(),
        shortcut(C::ToggleCompact, "b", M::CMD, "Toggle Sidebar", G::View),
        shortcut(C::Reload, "r", M::CMD, "Reload Page", G::View),
        shortcut(C::Stop, ".", M::CMD, "Stop Loading", G::View),
        shortcut(C::Back, "[", M::CMD, "Back", G::View),
        shortcut(C::Forward, "]", M::CMD, "Forward", G::View),
        shortcut(C::ZoomIn, "=", M::CMD, "Zoom in", G::View),
        shortcut(C::ZoomOut, "-", M::CMD, "Zoom out", G::View),
        shortcut(C::ZoomReset, "0", M::CMD, "Actual size", G::View),
        shortcut(C::Print, "p", M::CMD, "Print\u{2026}", G::File),
        shortcut(
            C::SavePdf,
            "p",
            M::CMD_SHIFT,
            "Save as PDF\u{2026}",
            G::File,
        ),
        shortcut(
            C::DevTools,
            "i",
            M::CMD_OPTION,
            "Developer tools",
            G::Developer,
        ),
        shortcut(
            C::DevConsole,
            "j",
            M::CMD_OPTION,
            "JavaScript console",
            G::Developer,
        ),
        shortcut(C::RecentTab, TAB_KEY, M::CTRL, "Last Used Tab", G::Tab),
        shortcut(
            C::RecentTabForward,
            TAB_KEY,
            M::CTRL_SHIFT,
            "Next Used Tab",
            G::Tab,
        ),
        shortcut(C::NextTab, DOWN_KEY, M::CMD_OPTION, "Next Tab", G::Tab),
        shortcut(
            C::PreviousTab,
            UP_KEY,
            M::CMD_OPTION,
            "Previous Tab",
            G::Tab,
        ),
        shortcut(C::TogglePin, "d", M::CMD, "Pin or Unpin Tab", G::Tab),
        shortcut(C::DuplicateTab, "d", M::CMD_SHIFT, "Duplicate Tab", G::Tab),
        shortcut(C::ToggleMute, "m", M::CTRL, "Mute or Unmute Tab", G::Tab),
        shortcut(C::ShowHistory, "y", M::CMD, "Show History", G::History),
        shortcut(
            C::ClearBrowsingData,
            DELETE_KEY,
            M::CMD_SHIFT,
            "Clear Browsing Data…",
            G::History,
        ),
    ];
    all.extend(super::split::shortcuts());
    for n in 1..=9u8 {
        let title = if n == 9 {
            "Last Tab".to_owned()
        } else {
            format!("Tab {n}")
        };
        all.push(Shortcut {
            command: C::SelectTab(n),
            key: n.to_string(),
            modifiers: M::CMD,
            title,
            group: G::Tab,
        });
    }
    all.push(shortcut(
        C::NewSpace,
        "n",
        M::CTRL_SHIFT,
        "New Space…",
        G::Spaces,
    ));
    all.push(shortcut(
        C::NextSpace,
        "]",
        M::CMD_SHIFT,
        "Next Space",
        G::Spaces,
    ));
    all.push(shortcut(
        C::PreviousSpace,
        "[",
        M::CMD_SHIFT,
        "Previous Space",
        G::Spaces,
    ));
    for n in 1..=9u8 {
        all.push(Shortcut {
            command: C::SelectSpace(n),
            key: n.to_string(),
            modifiers: M::CTRL,
            title: format!("Space {n}"),
            group: G::Spaces,
        });
    }
    all
}

/// Extra key equivalents for commands that already have a menu item.
///
/// The menu keeps these as hidden items, so the key works without a second
/// visible entry. ⌘+ zooms in as well as ⌘=, as in every Mac browser. ⌘S still
/// toggles the sidebar, as it did before ⌘B.
#[must_use]
pub fn alternate_shortcuts() -> Vec<Shortcut> {
    vec![
        shortcut(
            Command::ZoomIn,
            "+",
            Modifiers::CMD,
            "Zoom in",
            MenuGroup::View,
        ),
        shortcut(
            Command::ToggleCompact,
            "s",
            Modifiers::CMD,
            "Toggle Sidebar",
            MenuGroup::View,
        ),
    ]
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
    fn no_two_shortcuts_share_a_key() {
        let all: Vec<_> = shortcuts()
            .into_iter()
            .chain(alternate_shortcuts())
            .collect();
        let unique: HashSet<_> = all.iter().map(|s| (s.key.clone(), s.modifiers)).collect();
        assert_eq!(unique.len(), all.len());
    }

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
