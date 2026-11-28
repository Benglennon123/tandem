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
    /// Ask which profile the space showing loads in.
    SpaceProfile,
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
    /// Open settings over the window. The app delegate shows them.
    OpenSettings,
    /// Split view: split, swap panes or move focus. See [`super::super::split`].
    Split(super::super::split::SplitCommand),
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
            Self::CopyMarkdownUrl => 33,
            Self::ToggleEssential => 26,
            Self::NewSpace => 27,
            Self::RenameSpace => 28,
            Self::SpaceProfile => 29,
            Self::OpenSettings => 52,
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
            20 => Self::ShowHistory,
            21 => Self::ClearBrowsingData,
            50 => Self::NewWindow,
            51 => Self::NewPrivateWindow,
            52 => Self::OpenSettings,
            25 => Self::CopyUrl,
            33 => Self::CopyMarkdownUrl,
            26 => Self::ToggleEssential,
            27 => Self::NewSpace,
            28 => Self::RenameSpace,
            29 => Self::SpaceProfile,
            30..=32 => Self::Split(super::super::split::SplitCommand::from_tag(tag)?),
            101..=109 => Self::SelectTab(u8::try_from(tag - 100).ok()?),
            201..=209 => Self::SelectSpace(u8::try_from(tag - 200).ok()?),
            _ => return None,
        })
    }
}
