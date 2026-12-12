//! Chrome commands and their menu item tags.
//!
//! Menu items carry a [`Command`] as an integer tag, encoded with [`Command::tag`]
//! and decoded with [`Command::from_tag`].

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
    /// Add the active tab to its profile's Essentials, or take it out.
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
    /// Move docked DevTools to the next side: right, bottom, then a window.
    MoveDevTools,
    /// Show the page at another screen's size, such as a phone's, or stop.
    DeviceView,
    /// Show the tailors on the active page, with their switches. See ADR 0052.
    TailorsMenu,
    /// Reload the page without tailors.
    ReloadWithoutTailors,
    /// Sign in to the tandem account. See ADR 0063.
    SignIn,
    /// Sign out of the tandem account.
    SignOut,
    /// Open settings on the Account pane, from the account button on the shelf.
    ShowAccount,
    /// Add the extension on the active Chrome Web Store page to tandem. It loads
    /// after a restart. See ADR 0047.
    AddExtension,
    /// Open the command bar on browsing history.
    ShowHistory,
    /// Show closed tabs to pick one to reopen: the Closed panel in the sidebar,
    /// or the list in the command bar when the sidebar is hidden.
    ShowClosedTabs,
    /// Show the downloads: the Downloads list in the sidebar, or its card under
    /// the tab strip.
    ShowDownloads,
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
    /// Open settings over the window. The app delegate shows them.
    OpenSettings,
    /// Open the agents page over the window. The app delegate shows it. See ADR 0050.
    OpenAgents,
    /// Split view: split, swap panes or move focus. See [`super::super::split`].
    Split(super::super::split::SplitCommand),
    /// Turn ad and tracker blocking on (`true`) or off for the active tab's site,
    /// then reload it.
    SiteBlocking(bool),
    /// Make the active tab's page a web panel and open it.
    AddPanel,
    /// Close the open web panel, or open the one shown last.
    TogglePanel,
    /// Open the active agent tab's panel, or fold it to its rail.
    ToggleAgentPanel,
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
                | Self::MoveDevTools
                | Self::DeviceView
                | Self::TailorsMenu
                | Self::ReloadWithoutTailors
                | Self::AddExtension
        )
    }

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
            Self::MoveDevTools => 65,
            Self::DeviceView => 66,
            Self::TailorsMenu => 60,
            Self::ReloadWithoutTailors => 61,
            Self::SignIn => 62,
            Self::SignOut => 63,
            Self::ShowAccount => 64,
            Self::AddExtension => 47,
            Self::ShowHistory => 20,
            Self::ShowClosedTabs => 34,
            Self::ShowDownloads => 35,
            Self::ClearBrowsingData => 21,
            Self::NewWindow => 50,
            Self::NewPrivateWindow => 51,
            Self::CopyUrl => 25,
            Self::CopyMarkdownUrl => 33,
            Self::ToggleEssential => 26,
            Self::NewSpace => 27,
            Self::RenameSpace => 28,
            Self::OpenSettings => 52,
            Self::SiteBlocking(false) => 53,
            Self::SiteBlocking(true) => 54,
            Self::AddPanel => 55,
            Self::TogglePanel => 56,
            Self::OpenAgents => 57,
            Self::ToggleAgentPanel => 58,
            Self::Split(c) => c.tag(),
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
            65 => Self::MoveDevTools,
            66 => Self::DeviceView,
            60 => Self::TailorsMenu,
            61 => Self::ReloadWithoutTailors,
            62 => Self::SignIn,
            63 => Self::SignOut,
            64 => Self::ShowAccount,
            47 => Self::AddExtension,
            20 => Self::ShowHistory,
            34 => Self::ShowClosedTabs,
            35 => Self::ShowDownloads,
            21 => Self::ClearBrowsingData,
            50 => Self::NewWindow,
            51 => Self::NewPrivateWindow,
            52 => Self::OpenSettings,
            53 => Self::SiteBlocking(false),
            54 => Self::SiteBlocking(true),
            55 => Self::AddPanel,
            56 => Self::TogglePanel,
            57 => Self::OpenAgents,
            58 => Self::ToggleAgentPanel,
            25 => Self::CopyUrl,
            33 => Self::CopyMarkdownUrl,
            26 => Self::ToggleEssential,
            27 => Self::NewSpace,
            28 => Self::RenameSpace,
            30..=32 => Self::Split(super::super::split::SplitCommand::from_tag(tag)?),
            101..=109 => Self::SelectTab(u8::try_from(tag - 100).ok()?),
            201..=209 => Self::SelectSpace(u8::try_from(tag - 200).ok()?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::super::{alternate_shortcuts, shortcuts};
    use super::*;
    use crate::model::split::SplitCommand;

    /// Every command. The match below has no wildcard, so a new variant fails
    /// to compile until it is listed here too.
    fn all_commands() -> Vec<Command> {
        let mut all = vec![
            Command::NewTab,
            Command::EditUrl,
            Command::CloseTab,
            Command::ReopenClosedTab,
            Command::NextTab,
            Command::PreviousTab,
            Command::RecentTab,
            Command::RecentTabForward,
            Command::DuplicateTab,
            Command::TogglePin,
            Command::ToggleEssential,
            Command::NextSpace,
            Command::PreviousSpace,
            Command::NewSpace,
            Command::RenameSpace,
            Command::ToggleCompact,
            Command::Back,
            Command::Forward,
            Command::Reload,
            Command::Stop,
            Command::Find,
            Command::FindNext,
            Command::FindPrevious,
            Command::CloseFind,
            Command::ToggleMute,
            Command::ZoomIn,
            Command::ZoomOut,
            Command::ZoomReset,
            Command::Print,
            Command::SavePdf,
            Command::DevTools,
            Command::DevConsole,
            Command::MoveDevTools,
            Command::DeviceView,
            Command::TailorsMenu,
            Command::ReloadWithoutTailors,
            Command::SignIn,
            Command::SignOut,
            Command::ShowAccount,
            Command::ShowHistory,
            Command::ShowClosedTabs,
            Command::ShowDownloads,
            Command::ClearBrowsingData,
            Command::NewWindow,
            Command::NewPrivateWindow,
            Command::CopyUrl,
            Command::CopyMarkdownUrl,
            Command::OpenSettings,
            Command::OpenAgents,
            Command::AddExtension,
            Command::AddPanel,
            Command::TogglePanel,
            Command::ToggleAgentPanel,
            Command::Split(SplitCommand::Toggle),
            Command::Split(SplitCommand::Swap),
            Command::Split(SplitCommand::FocusOther),
            Command::SiteBlocking(false),
            Command::SiteBlocking(true),
        ];
        all.extend((1..=9).map(Command::SelectTab));
        all.extend((1..=9).map(Command::SelectSpace));
        for c in &all {
            match c {
                Command::NewTab
                | Command::EditUrl
                | Command::CloseTab
                | Command::ReopenClosedTab
                | Command::SelectTab(_)
                | Command::NextTab
                | Command::PreviousTab
                | Command::RecentTab
                | Command::RecentTabForward
                | Command::DuplicateTab
                | Command::TogglePin
                | Command::ToggleEssential
                | Command::SelectSpace(_)
                | Command::NextSpace
                | Command::PreviousSpace
                | Command::NewSpace
                | Command::RenameSpace
                | Command::ToggleCompact
                | Command::Back
                | Command::Forward
                | Command::Reload
                | Command::Stop
                | Command::Find
                | Command::FindNext
                | Command::FindPrevious
                | Command::CloseFind
                | Command::ToggleMute
                | Command::ZoomIn
                | Command::ZoomOut
                | Command::ZoomReset
                | Command::Print
                | Command::SavePdf
                | Command::DevTools
                | Command::DevConsole
                | Command::MoveDevTools
                | Command::DeviceView
                | Command::TailorsMenu
                | Command::ReloadWithoutTailors
                | Command::SignIn
                | Command::SignOut
                | Command::ShowAccount
                | Command::AddExtension
                | Command::ShowHistory
                | Command::ShowClosedTabs
                | Command::ShowDownloads
                | Command::ClearBrowsingData
                | Command::NewWindow
                | Command::NewPrivateWindow
                | Command::CopyUrl
                | Command::CopyMarkdownUrl
                | Command::OpenSettings
                | Command::OpenAgents
                | Command::SiteBlocking(_)
                | Command::AddPanel
                | Command::TogglePanel
                | Command::ToggleAgentPanel
                | Command::Split(
                    SplitCommand::Toggle | SplitCommand::Swap | SplitCommand::FocusOther,
                ) => {}
            }
        }
        all
    }

    /// Commands the human reaches some other way than a key: the command bar,
    /// the tab menu or the space menu. Settings has ⌘, through the app menu's
    /// standard item, not through this table.
    const NO_SHORTCUT: [Command; 14] = [
        Command::MoveDevTools,
        Command::TailorsMenu,
        Command::ReloadWithoutTailors,
        Command::SignIn,
        Command::SignOut,
        Command::ShowAccount,
        Command::ToggleEssential,
        Command::AddExtension,
        Command::AddPanel,
        Command::RenameSpace,
        Command::Split(SplitCommand::Swap),
        Command::OpenSettings,
        Command::SiteBlocking(false),
        Command::SiteBlocking(true),
    ];

    #[test]
    fn every_tag_is_unique_and_round_trips() {
        let mut seen = HashMap::new();
        for c in all_commands() {
            if let Some(other) = seen.insert(c.tag(), c) {
                panic!("{c:?} and {other:?} share tag {}", c.tag());
            }
            assert_eq!(Command::from_tag(c.tag()), Some(c));
        }
    }

    #[test]
    fn unused_tags_decode_to_nothing() {
        let used: HashSet<_> = all_commands().into_iter().map(Command::tag).collect();
        for tag in -1..=300 {
            assert_eq!(
                Command::from_tag(tag).is_some(),
                used.contains(&tag),
                "{tag}"
            );
        }
    }

    /// Zero is AppKit's default tag, so no command may use it.
    #[test]
    fn no_command_uses_the_default_tag() {
        assert!(all_commands().iter().all(|c| c.tag() != 0));
    }

    #[test]
    fn positions_run_one_to_nine() {
        for base in [100, 200] {
            assert_eq!(Command::from_tag(base), None);
            assert_eq!(Command::from_tag(base + 10), None);
        }
        assert_eq!(Command::from_tag(109), Some(Command::SelectTab(9)));
        assert_eq!(Command::from_tag(201), Some(Command::SelectSpace(1)));
    }

    #[test]
    fn only_the_listed_commands_lack_a_shortcut() {
        let bound: HashSet<_> = shortcuts().into_iter().map(|s| s.command).collect();
        for c in all_commands() {
            assert_eq!(bound.contains(&c), !NO_SHORTCUT.contains(&c), "{c:?}");
        }
    }

    /// Each command shows one key in the menu. Extra keys go through
    /// [`super::super::alternate_shortcuts`], which hides them.
    #[test]
    fn each_command_has_one_visible_shortcut() {
        let mut seen = HashSet::new();
        for s in shortcuts() {
            assert!(seen.insert(s.command), "{:?} listed twice", s.command);
        }
        for alt in alternate_shortcuts() {
            assert!(!NO_SHORTCUT.contains(&alt.command));
        }
    }

    /// Page commands go to the page, so they must not be things the chrome
    /// owns, like tabs, spaces or the find bar.
    #[test]
    fn page_commands_are_the_page_tools() {
        let page: Vec<_> = all_commands()
            .into_iter()
            .filter(|c| c.is_page_command())
            .collect();
        assert_eq!(
            page,
            [
                Command::Back,
                Command::Forward,
                Command::Reload,
                Command::Stop,
                Command::ZoomIn,
                Command::ZoomOut,
                Command::ZoomReset,
                Command::Print,
                Command::SavePdf,
                Command::DevTools,
                Command::DevConsole,
                Command::MoveDevTools,
                Command::DeviceView,
                Command::TailorsMenu,
                Command::ReloadWithoutTailors,
                Command::AddExtension,
            ]
        );
    }
}
