//! The shortcuts tandem ships with, and every action a shortcut can reach.
//!
//! The human can move any of these in Settings. [`super::Keymap`] holds their
//! changes. These tables never change at run time.

use super::{
    Command, DELETE_KEY, DOWN_KEY, ESCAPE_KEY, F12_KEY, KeyBinding, MenuGroup, Modifiers, Shortcut,
    TAB_KEY, UP_KEY, shortcut,
};
use crate::model::split::SplitCommand;

/// One action the human can give a shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// What it does.
    pub command: Command,
    /// Its menu item title.
    pub title: String,
    /// The menu it appears in.
    pub group: MenuGroup,
    /// The key it has out of the box, if any.
    pub default: Option<KeyBinding>,
}

/// Every action a shortcut can reach, in menu order: the shortcuts tandem ships,
/// then the actions it ships without a key.
#[must_use]
pub fn actions() -> Vec<Action> {
    let shipped = default_shortcuts().into_iter().map(|s| Action {
        default: Some(KeyBinding::new(&s.key, s.modifiers)),
        command: s.command,
        title: s.title,
        group: s.group,
    });
    let unbound = [
        (
            Command::ToggleEssential,
            "Add to or Remove from Essentials",
            MenuGroup::Tab,
        ),
        (
            Command::Split(SplitCommand::Swap),
            "Swap Split Panes",
            MenuGroup::Tab,
        ),
        (
            Command::RenameSpace,
            "Rename Space\u{2026}",
            MenuGroup::Spaces,
        ),
        (
            Command::MoveDevTools,
            "Move developer tools",
            MenuGroup::Developer,
        ),
    ]
    .into_iter()
    .map(|(command, title, group)| Action {
        command,
        title: title.to_owned(),
        group,
        default: None,
    });
    shipped.chain(unbound).collect()
}

/// Every chrome shortcut as tandem ships it, in menu order.
#[must_use]
pub fn default_shortcuts() -> Vec<Shortcut> {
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
        super::super::link::copy_markdown_shortcut(),
        shortcut(C::ToggleCompact, "b", M::CMD, "Toggle Sidebar", G::View),
        shortcut(C::OpenAgents, "a", M::CMD_SHIFT, "Agents", G::View),
        shortcut(
            C::ToggleAgentPanel,
            "b",
            M::CMD_OPTION,
            "Toggle Agent Panel",
            G::View,
        ),
        shortcut(
            C::TogglePanel,
            "p",
            M::CMD_OPTION,
            "Toggle Web Panel",
            G::View,
        ),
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
        shortcut(
            C::DeviceView,
            "m",
            M::CMD_SHIFT,
            "Device view",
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
            C::ShowClosedTabs,
            "y",
            M::CMD_SHIFT,
            "Closed Tabs",
            G::History,
        ),
        shortcut(
            C::ShowDownloads,
            "l",
            M::CMD_OPTION,
            "Downloads",
            G::History,
        ),
        shortcut(
            C::ClearBrowsingData,
            DELETE_KEY,
            M::CMD_SHIFT,
            "Clear Browsing Data…",
            G::History,
        ),
    ];
    all.extend(super::super::split::shortcuts());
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
pub fn default_alternates() -> Vec<Shortcut> {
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
        // F12 opens and closes developer tools, as in Chrome on Windows and Linux.
        shortcut(
            Command::DevTools,
            F12_KEY,
            Modifiers::NONE,
            "Developer tools",
            MenuGroup::Developer,
        ),
    ]
}
