//! Each command's stable name, as usage telemetry reports it, and its id, as the
//! shortcut settings store it.

use super::Command;
use crate::model::split::SplitCommand;

impl Command {
    /// A stable snake case name, such as `new_tab`. Never changes once shipped,
    /// so usage stays comparable across versions.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::NewTab => "new_tab",
            Self::EditUrl => "edit_url",
            Self::CloseTab => "close_tab",
            Self::ReopenClosedTab => "reopen_closed_tab",
            Self::SelectTab(_) => "select_tab",
            Self::NextTab => "next_tab",
            Self::PreviousTab => "previous_tab",
            Self::RecentTab => "recent_tab",
            Self::RecentTabForward => "recent_tab_forward",
            Self::DuplicateTab => "duplicate_tab",
            Self::TogglePin => "toggle_pin",
            Self::ToggleEssential => "toggle_essential",
            Self::SelectSpace(_) => "select_space",
            Self::NextSpace => "next_space",
            Self::PreviousSpace => "previous_space",
            Self::NewSpace => "new_space",
            Self::RenameSpace => "rename_space",
            Self::ToggleCompact => "toggle_compact",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
            Self::Stop => "stop",
            Self::Find => "find",
            Self::FindNext => "find_next",
            Self::FindPrevious => "find_previous",
            Self::CloseFind => "close_find",
            Self::ToggleMute => "toggle_mute",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::ZoomReset => "zoom_reset",
            Self::Print => "print",
            Self::SavePdf => "save_pdf",
            Self::DevTools => "dev_tools",
            Self::DevConsole => "dev_console",
            Self::MoveDevTools => "move_dev_tools",
            Self::DeviceView => "device_view",
            Self::TailorsMenu => "tailors_menu",
            Self::ReloadWithoutTailors => "reload_without_tailors",
            Self::SignIn => "sign_in",
            Self::SignOut => "sign_out",
            Self::ShowAccount => "show_account",
            Self::AddExtension => "add_extension",
            Self::ShowHistory => "show_history",
            Self::ShowClosedTabs => "show_closed_tabs",
            Self::ShowDownloads => "show_downloads",
            Self::ClearBrowsingData => "clear_browsing_data",
            Self::NewWindow => "new_window",
            Self::NewPrivateWindow => "new_private_window",
            Self::CopyUrl => "copy_url",
            Self::CopyMarkdownUrl => "copy_markdown_url",
            Self::OpenSettings => "open_settings",
            Self::OpenAgents => "open_agents",
            Self::SiteBlocking(false) => "site_blocking_off",
            Self::SiteBlocking(true) => "site_blocking_on",
            Self::AddPanel => "add_panel",
            Self::TogglePanel => "toggle_panel",
            Self::ToggleAgentPanel => "toggle_agent_panel",
            Self::Split(SplitCommand::Toggle) => "split_toggle",
            Self::Split(SplitCommand::Swap) => "split_swap",
            Self::Split(SplitCommand::FocusOther) => "split_focus_other",
        }
    }

    /// A stable id, unique to the command: its [`Command::name`], with the
    /// position for the numbered ones, such as `select_tab_3`. The settings file
    /// keys shortcuts by it, so it never changes once shipped.
    #[must_use]
    pub fn id(self) -> String {
        match self {
            Self::SelectTab(n) | Self::SelectSpace(n) => format!("{}_{n}", self.name()),
            other => other.name().to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_snake_case_words() {
        for c in [
            Command::NewTab,
            Command::SelectTab(3),
            Command::Split(SplitCommand::Swap),
        ] {
            let n = c.name();
            assert!(
                n.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
                "{n}"
            );
        }
    }

    #[test]
    fn every_action_has_its_own_id() {
        let mut seen = std::collections::HashSet::new();
        for a in super::super::actions() {
            assert!(seen.insert(a.command.id()), "{:?}", a.command);
        }
        assert_eq!(Command::SelectTab(3).id(), "select_tab_3");
        assert_eq!(Command::SelectSpace(9).id(), "select_space_9");
        assert_eq!(Command::TogglePin.id(), "toggle_pin");
    }
}
