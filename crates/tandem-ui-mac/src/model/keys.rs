//! Chrome commands and their keyboard shortcuts.
//!
//! The AppKit layer builds the menu bar from [`shortcuts`], so every shortcut is
//! also discoverable in a menu. Menu items carry a command as an integer tag.

/// Something the human can ask the chrome to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    /// Open the command bar to make a new tab.
    NewTab,
    /// Open the command bar on the current URL.
    EditUrl,
    /// Close the active tab.
    CloseTab,
    /// Reopen the last closed tab.
    ReopenClosedTab,
    /// Show the tab at a 1-based position. 9 is the last tab.
    SelectTab(u8),
    /// Show the next tab in sidebar order.
    NextTab,
    /// Show the previous tab in sidebar order.
    PreviousTab,
    /// Show the tab used before this one. Held Control walks further back.
    RecentTab,
    /// Step forward again through recently used tabs.
    RecentTabForward,
    /// Open a copy of the active tab below it.
    DuplicateTab,
    /// Pin or unpin the active tab.
    TogglePin,
    /// Add the active tab to the window's Essentials, or take it out.
    ToggleEssential,
    /// Show the space at a 1-based position.
    SelectSpace(u8),
    /// Show the next space.
    NextSpace,
    /// Show the previous space.
    PreviousSpace,
    /// Ask for a name, then add a space and show it.
    NewSpace,
    /// Ask for a new name for the space showing.
    RenameSpace,
    /// Switch between the full sidebar and compact mode.
    ToggleCompact,
    /// Go back in the active tab's history.
    Back,
    /// Go forward in the active tab's history.
    Forward,
    /// Reload the active tab.
    Reload,
    /// Stop loading the page.
    Stop,
    /// Open the find bar on the active tab.
    Find,
    /// Go to the next match in the page.
    FindNext,
    /// Go to the previous match in the page.
    FindPrevious,
    /// Close the find bar.
    CloseFind,
    /// Mute or unmute the active tab.
    ToggleMute,
    /// Make the page larger. Remembered for the page's host.
    ZoomIn,
    /// Make the page smaller. Remembered for the page's host.
    ZoomOut,
    /// Put the page back to 100 percent.
    ZoomReset,
    /// Print the page with the system print dialog.
    Print,
    /// Save the page as a PDF file.
    SavePdf,
    /// Open DevTools for the active tab.
    DevTools,
    /// Open DevTools on the console.
    DevConsole,
    /// Open the command bar on browsing history.
    ShowHistory,
    /// Ask how much history to clear, then clear it.
    ClearBrowsingData,
    /// Open a new window with its own sidebar and tabs.
    NewWindow,
    /// Open a private window: no agents, nothing kept on disk.
    NewPrivateWindow,
    /// Copy the active tab's URL.
    CopyUrl,
    /// Copy the active tab as a Markdown link: `[Title](url)`.
    CopyMarkdownUrl,
}

impl Command {
    /// True for commands the page handles rather than the chrome.
    #[must_use]
    pub fn is_page_command(self) -> bool {
        matches!(
            self,
            Self::Back
                | Self::Forward
                | Self::Reload
                | Self::Stop
                | Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomReset
                | Self::Print
                | Self::SavePdf
                | Self::DevTools
                | Self::DevConsole
        )
    }
}

impl Command {
    /// Encodes the command as a menu item tag.
    #[must_use]
    pub fn tag(self) -> isize {
        match self {
            Self::NewTab => 1,
            Self::EditUrl => 2,
            Self::CloseTab => 3,
            Self::ReopenClosedTab => 4,
            Self::NextTab => 5,
            Self::PreviousTab => 6,
            Self::TogglePin => 7,
            Self::NextSpace => 8,
            Self::PreviousSpace => 9,
            Self::ToggleCompact => 10,
            Self::Back => 11,
            Self::Forward => 12,
            Self::Reload => 13,
            Self::Stop => 14,
            Self::Find => 15,
            Self::FindNext => 16,
            Self::FindPrevious => 17,
            Self::CloseFind => 18,
            Self::ToggleMute => 19,
            Self::RecentTab => 22,
            Self::RecentTabForward => 23,
            Self::DuplicateTab => 24,
            Self::ZoomIn => 40,
            Self::ZoomOut => 41,
            Self::ZoomReset => 42,
            Self::Print => 43,
            Self::SavePdf => 44,
            Self::DevTools => 45,
            Self::DevConsole => 46,
            Self::ShowHistory => 20,
            Self::ClearBrowsingData => 21,
            Self::NewWindow => 50,
            Self::NewPrivateWindow => 51,
            Self::CopyUrl => 25,
            Self::CopyMarkdownUrl => 29,
            Self::ToggleEssential => 26,
            Self::NewSpace => 27,
            Self::RenameSpace => 28,
            Self::SelectTab(n) => 100 + isize::from(n),
            Self::SelectSpace(n) => 200 + isize::from(n),
        }
    }

    /// Decodes a menu item tag.
    #[must_use]
    pub fn from_tag(tag: isize) -> Option<Self> {
        Some(match tag {
            1 => Self::NewTab,
            2 => Self::EditUrl,
            3 => Self::CloseTab,
            4 => Self::ReopenClosedTab,
            5 => Self::NextTab,
            6 => Self::PreviousTab,
            7 => Self::TogglePin,
            8 => Self::NextSpace,
            9 => Self::PreviousSpace,
            10 => Self::ToggleCompact,
            11 => Self::Back,
            12 => Self::Forward,
            13 => Self::Reload,
            14 => Self::Stop,
            15 => Self::Find,
            16 => Self::FindNext,
            17 => Self::FindPrevious,
            18 => Self::CloseFind,
            19 => Self::ToggleMute,
            22 => Self::RecentTab,
            23 => Self::RecentTabForward,
            24 => Self::DuplicateTab,
            40 => Self::ZoomIn,
            41 => Self::ZoomOut,
            42 => Self::ZoomReset,
            43 => Self::Print,
            44 => Self::SavePdf,
            45 => Self::DevTools,
            46 => Self::DevConsole,
            20 => Self::ShowHistory,
            21 => Self::ClearBrowsingData,
            50 => Self::NewWindow,
            51 => Self::NewPrivateWindow,
            25 => Self::CopyUrl,
            29 => Self::CopyMarkdownUrl,
            26 => Self::ToggleEssential,
            27 => Self::NewSpace,
            28 => Self::RenameSpace,
            101..=109 => Self::SelectTab(u8::try_from(tag - 100).ok()?),
            201..=209 => Self::SelectSpace(u8::try_from(tag - 200).ok()?),
            _ => return None,
        })
    }
}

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

fn shortcut(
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
