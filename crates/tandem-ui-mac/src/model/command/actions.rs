//! Actions in the command bar: chrome commands found by name.
//!
//! Typing "pin" offers "Pin tab". Choosing it runs the same [`Command`] the
//! menu item runs. Actions rank below a strong tab or history match.

use super::super::account::{self, AccountState};
use super::super::browser::{Browser, Section};
use super::super::fuzzy::fuzzy_match;
use super::super::keys::{Command, active};
use super::super::split::SplitCommand;
use super::super::tab_menu::site_blocking_title;
use super::{CommandAction, CommandItem, RowKind};

/// Points an action gives up next to a tab or page with the same match.
const ACTION_PENALTY: i64 = 12;

/// Shortest input that offers actions. One letter matches too much.
const MIN_QUERY: usize = 2;

/// Shortest input that lets an action lead over a web search, when the input
/// starts its name.
const MIN_LEAD: usize = 3;

/// When an action makes sense.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Needs {
    Nothing,
    /// An active tab.
    Tab,
    /// An active tab that is not pinned and not an Essential.
    Unpinned,
    /// An active pinned tab.
    Pinned,
    /// An active tab of yours that is not an Essential, with room in the grid.
    CanBeEssential,
    /// An active Essential.
    Essential,
    /// An active tab outside a split, with a tab to split with.
    SplitPartner,
    /// An active tab in a split.
    Split,
    /// An active tab, with tailors on. See ADR 0052.
    Tailors,
    /// The account on, with nobody signed in. See ADR 0063.
    SignedOut,
    /// The account on, with someone signed in.
    SignedIn,
    /// An active tab on an extension's Chrome Web Store page, with extensions on.
    StorePage,
    /// An active tab on a site that blocks ads and trackers.
    BlockingOn,
    /// An active tab on a site that shows them.
    BlockingOff,
    /// An active tab of yours on a web page, which can be a web panel.
    WebPage,
    /// An active tab an agent drives or drove, which has the agent panel.
    AgentTab,
}

/// The actions the bar offers, with the words that find them.
const ACTIONS: &[(Command, &str, Needs)] = &[
    (
        Command::ToggleCompact,
        "Toggle compact mode",
        Needs::Nothing,
    ),
    (Command::TogglePin, "Pin tab", Needs::Unpinned),
    (Command::TogglePin, "Unpin tab", Needs::Pinned),
    (
        Command::ToggleEssential,
        "Add to Essentials",
        Needs::CanBeEssential,
    ),
    (
        Command::ToggleEssential,
        "Remove from Essentials",
        Needs::Essential,
    ),
    (Command::CloseTab, "Close tab", Needs::Tab),
    (
        Command::ReopenClosedTab,
        "Reopen closed tab",
        Needs::Nothing,
    ),
    (Command::CopyUrl, "Copy URL", Needs::Tab),
    (Command::CopyMarkdownUrl, "Copy Markdown link", Needs::Tab),
    (Command::NewWindow, "New window", Needs::Nothing),
    (
        Command::NewPrivateWindow,
        "New private window",
        Needs::Nothing,
    ),
    (Command::ShowHistory, "Show history", Needs::Nothing),
    (Command::ShowClosedTabs, "Closed tabs", Needs::Nothing),
    (Command::ShowDownloads, "Downloads", Needs::Nothing),
    (
        Command::ClearBrowsingData,
        "Clear browsing data",
        Needs::Nothing,
    ),
    (Command::OpenSettings, "Settings", Needs::Nothing),
    (Command::OpenAgents, "Agents", Needs::Nothing),
    (Command::SignIn, "Sign in to tandem", Needs::SignedOut),
    (Command::SignOut, "Sign out of tandem", Needs::SignedIn),
    (Command::AddPanel, "Add page to web panels", Needs::WebPage),
    (Command::TogglePanel, "Toggle web panel", Needs::Nothing),
    (
        Command::ToggleAgentPanel,
        "Show or fold agent panel",
        Needs::AgentTab,
    ),
    (Command::NewSpace, "New space", Needs::Nothing),
    (Command::RenameSpace, "Rename space", Needs::Nothing),
    (Command::NextSpace, "Next space", Needs::Nothing),
    (Command::PreviousSpace, "Previous space", Needs::Nothing),
    (Command::NextTab, "Next tab", Needs::Nothing),
    (Command::PreviousTab, "Previous tab", Needs::Nothing),
    (Command::ToggleMute, "Mute or unmute tab", Needs::Tab),
    (Command::Find, "Find in page", Needs::Tab),
    (Command::Reload, "Reload page", Needs::Tab),
    (Command::ZoomIn, "Zoom in", Needs::Tab),
    (Command::ZoomOut, "Zoom out", Needs::Tab),
    (Command::ZoomReset, "Actual size", Needs::Tab),
    (Command::Print, "Print page", Needs::Tab),
    (Command::SavePdf, "Save as PDF", Needs::Tab),
    (Command::DevTools, "Developer tools", Needs::Tab),
    (Command::MoveDevTools, "Move developer tools", Needs::Tab),
    (Command::DeviceView, "Device view", Needs::Tab),
    (
        Command::TailorsMenu,
        "Tailors for this site",
        Needs::Tailors,
    ),
    (
        Command::ReloadWithoutTailors,
        "Reload without tailors",
        Needs::Tailors,
    ),
    (
        Command::AddExtension,
        "Add extension to tandem",
        Needs::StorePage,
    ),
    (
        Command::Split(SplitCommand::Toggle),
        "Open in split view",
        Needs::SplitPartner,
    ),
    (
        Command::Split(SplitCommand::Toggle),
        "Close split view",
        Needs::Split,
    ),
    (
        Command::Split(SplitCommand::Swap),
        "Swap split panes",
        Needs::Split,
    ),
    (
        Command::Split(SplitCommand::FocusOther),
        "Focus other pane",
        Needs::Split,
    ),
    (
        Command::SiteBlocking(false),
        site_blocking_title(true),
        Needs::BlockingOn,
    ),
    (
        Command::SiteBlocking(true),
        site_blocking_title(false),
        Needs::BlockingOff,
    ),
];

/// One matched action.
pub(super) struct ActionMatch {
    /// Score, already lowered to rank below tabs and pages.
    pub(super) score: i64,
    /// The input starts the action's name, so it may lead over a search.
    pub(super) leads: bool,
    pub(super) item: CommandItem,
}

/// Actions whose names match `q`, in catalog order. `site_blocking` says whether
/// the active tab's site blocks ads, or is `None` off the web.
pub(super) fn match_actions(
    q: &str,
    browser: &Browser,
    site_blocking: Option<bool>,
) -> Vec<ActionMatch> {
    let q = q.trim();
    let len = q.chars().count();
    if len < MIN_QUERY {
        return Vec::new();
    }
    let lower = q.to_lowercase();
    let account = account::state();
    let active = browser.active_tab().map(|t| t.id);
    let section = active.and_then(|t| browser.position(t)).map(|(s, _)| s);
    ACTIONS
        .iter()
        .filter(|(_, _, needs)| match needs {
            Needs::Nothing => true,
            Needs::Tab => active.is_some(),
            Needs::Unpinned => matches!(section, Some(Section::Tabs | Section::Agents)),
            Needs::Pinned => section == Some(Section::Pinned),
            Needs::CanBeEssential => active.is_some_and(|t| browser.can_add_essential(t)),
            Needs::Essential => section == Some(Section::Essentials),
            Needs::SplitPartner => active.is_some_and(|t| {
                browser.active_split().is_none() && browser.split_partner(t).is_some()
            }),
            Needs::Split => browser.active_split().is_some(),
            Needs::Tailors => active.is_some() && super::super::tailors::enabled(),
            Needs::SignedOut | Needs::SignedIn => account_allows(*needs, account),
            Needs::StorePage => browser
                .active_tab()
                .is_some_and(|t| offers_add_extension(&t.url)),
            Needs::BlockingOn => active.is_some() && site_blocking == Some(true),
            Needs::BlockingOff => active.is_some() && site_blocking == Some(false),
            Needs::WebPage => browser.active_tab().is_some_and(|t| {
                t.agent.is_none() && super::super::web_panel::menu::can_be_panel(&t.url)
            }),
            Needs::AgentTab => browser.active_tab().is_some_and(|t| t.agent.is_some()),
        })
        .filter_map(|&(command, title, _)| {
            let m = fuzzy_match(q, title)?;
            let words = words_start(&lower, &title.to_lowercase());
            if !m.is_contiguous() && !words {
                return None;
            }
            Some(ActionMatch {
                score: m.score - ACTION_PENALTY,
                leads: len >= MIN_LEAD && title.to_lowercase().starts_with(&lower),
                item: CommandItem {
                    action: CommandAction::Run(command),
                    title: title.to_owned(),
                    subtitle: shortcut_label(command).unwrap_or_default(),
                    hint: "Run",
                    agent: false,
                    kind: RowKind::Action,
                },
            })
        })
        .collect()
}

/// True if each word of `q` starts a word of `title`, in order.
/// True when "Add extension to tandem" fits a tab at `url`: an extension's page
/// in the Chrome Web Store, while extensions are `enabled`.
fn offers_add_extension(url: &str) -> bool {
    tandem_extensions::ExtensionId::from_store_url(url).is_some()
}

fn words_start(q: &str, title: &str) -> bool {
    let mut words = title.split_whitespace();
    q.split_whitespace()
        .all(|w| words.by_ref().any(|t| t.starts_with(w)))
}

/// The shortcut for `command` as the menu shows it, such as "⇧⌘C".
#[must_use]
pub fn shortcut_label(command: Command) -> Option<String> {
    // The app menu's Settings item sits outside the chrome shortcuts.
    if command == Command::OpenSettings {
        return Some("⌘,".to_owned());
    }
    active().binding(command).map(|b| b.label())
}

/// A button tooltip that names its shortcut, such as "Copy URL  ⇧⌘C".
#[must_use]
pub fn tool_tip(label: &str, command: Command) -> String {
    match shortcut_label(command) {
        Some(keys) => format!("{label}  {keys}"),
        None => label.to_owned(),
    }
}

/// Whether the account stands as an account action needs: sign in when signed out,
/// sign out when signed in, neither while the account is off.
fn account_allows(needs: Needs, account: AccountState) -> bool {
    match needs {
        Needs::SignedOut => account == AccountState::SignedOut,
        Needs::SignedIn => account == AccountState::SignedIn,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(q: &str, b: &Browser) -> Vec<String> {
        match_actions(q, b, None)
            .into_iter()
            .map(|m| m.item.title)
            .collect()
    }

    #[test]
    fn finds_actions_by_name_and_word_starts() {
        let mut b = Browser::default();
        b.open_tab("https://a.test/", "A");
        assert_eq!(titles("compact", &b), ["Toggle compact mode"]);
        assert!(titles("cl ta", &b).contains(&"Close tab".to_owned()));
        assert!(titles("new priv", &b).contains(&"New private window".to_owned()));
        assert!(titles("x", &b).is_empty(), "one letter offers nothing");
        assert!(titles("zzqx", &b).is_empty());
    }

    #[test]
    fn add_extension_shows_only_on_store_pages_with_extensions_on() {
        let store =
            "https://chromewebstore.google.com/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb";
        assert!(offers_add_extension(store));
        assert!(!offers_add_extension("https://chromewebstore.google.com/"));
        assert!(!offers_add_extension("https://a.test/"));
        assert_eq!(
            Command::from_tag(Command::AddExtension.tag()),
            Some(Command::AddExtension)
        );
        assert!(Command::AddExtension.is_page_command());
    }

    #[test]
    fn blocking_offers_the_switch_for_the_site_showing() {
        let mut b = Browser::default();
        b.open_tab("https://news.test/", "News");
        let found = |on| -> Vec<CommandAction> {
            match_actions("blocking", &b, on)
                .into_iter()
                .map(|m| m.item.action)
                .collect()
        };
        assert_eq!(
            found(Some(true)),
            [CommandAction::Run(Command::SiteBlocking(false))]
        );
        assert_eq!(
            found(Some(false)),
            [CommandAction::Run(Command::SiteBlocking(true))]
        );
        assert!(found(None).is_empty(), "nothing off the web");
        let off = match_actions("turn off block", &b, Some(true));
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].item.title, "Turn off blocking on this site");
        assert!(off[0].leads);
    }

    #[test]
    fn blocking_needs_a_tab() {
        let b = Browser::default();
        assert!(match_actions("blocking", &b, Some(true)).is_empty());
    }

    #[test]
    fn settings_are_one_search_away() {
        let b = Browser::default();
        let found = match_actions("settings", &b, None);
        assert_eq!(found.len(), 1);
        assert!(found[0].leads);
        assert_eq!(
            found[0].item.action,
            CommandAction::Run(Command::OpenSettings)
        );
        assert_eq!(found[0].item.subtitle, "⌘,");
        assert_eq!(titles("sett", &b), ["Settings"]);
        assert_eq!(
            Command::from_tag(Command::OpenSettings.tag()),
            Some(Command::OpenSettings)
        );
    }

    #[test]
    fn account_actions_follow_the_account() {
        use super::account_allows;
        use crate::model::account::AccountState::{Off, SignedIn, SignedOut};
        assert!(account_allows(Needs::SignedOut, SignedOut));
        assert!(!account_allows(Needs::SignedOut, SignedIn));
        assert!(account_allows(Needs::SignedIn, SignedIn));
        assert!(!account_allows(Needs::SignedIn, SignedOut));
        assert!(!account_allows(Needs::SignedOut, Off));
        assert!(!account_allows(Needs::SignedIn, Off));
        let titles: Vec<&str> = ACTIONS
            .iter()
            .filter(|(_, _, n)| matches!(n, Needs::SignedIn | Needs::SignedOut))
            .map(|(_, t, _)| *t)
            .collect();
        assert_eq!(titles, ["Sign in to tandem", "Sign out of tandem"]);
    }

    #[test]
    fn tailor_actions_need_tailors_on_and_a_tab() {
        let mut b = Browser::default();
        assert!(titles("tailors", &b).is_empty());
        b.open_tab("https://a.test/", "A");
        crate::model::tailors::set_enabled(true);
        let found = titles("tailors", &b);
        crate::model::tailors::set_enabled(false);
        assert_eq!(found, ["Tailors for this site", "Reload without tailors"]);
    }

    #[test]
    fn tab_actions_need_a_tab_and_pin_follows_state() {
        let empty = Browser::default();
        // "Close tab" needs a tab. The closed tab actions do not.
        assert_eq!(
            titles("close tab", &empty),
            ["Reopen closed tab", "Closed tabs"]
        );
        let mut b = Browser::default();
        let tab = b.open_tab("https://a.test/", "A");
        assert_eq!(titles("pin tab", &b), ["Pin tab"]);
        assert!(b.set_pinned(tab, true).is_ok());
        assert_eq!(titles("unpin", &b), ["Unpin tab"]);
        assert!(titles("pin tab", &b).is_empty());
    }

    #[test]
    fn split_actions_follow_the_split() {
        let mut b = Browser::default();
        let a = b.open_tab("https://a.test/", "A");
        assert!(titles("split", &b).is_empty(), "nothing to split with");
        let c = b.open_tab("https://b.test/", "B");
        assert_eq!(titles("split", &b), ["Open in split view"]);
        assert!(b.split(a, c).is_ok());
        assert_eq!(
            titles("split", &b),
            ["Close split view", "Swap split panes"]
        );
        assert_eq!(titles("other pane", &b), ["Focus other pane"]);
        assert_eq!(
            shortcut_label(Command::Split(SplitCommand::Toggle)).as_deref(),
            Some("⌥⌘S")
        );
    }

    #[test]
    fn essentials_actions_follow_the_active_tab() {
        let mut b = Browser::default();
        let tab = b.open_tab("https://a.test/", "A");
        assert_eq!(titles("essentials", &b), ["Add to Essentials"]);
        assert!(b.add_essential(tab, 0).is_ok());
        assert_eq!(titles("essentials", &b), ["Remove from Essentials"]);
        assert!(
            titles("pin tab", &b).is_empty(),
            "an Essential is not pinned"
        );
        let agent = b.open_agent_tab("claude", "https://x.test/", "");
        assert!(b.activate(agent).is_ok());
        assert!(titles("add to ess", &b).is_empty());
    }

    #[test]
    fn the_agent_panel_action_shows_only_on_an_agent_tab() {
        let mut b = Browser::default();
        b.open_tab("https://a.test/", "A");
        assert!(titles("agent panel", &b).is_empty());
        let agent = b.open_agent_tab("claude", "https://x.test/", "");
        assert!(b.activate(agent).is_ok());
        assert_eq!(titles("agent panel", &b), ["Show or fold agent panel"]);
        assert_eq!(
            shortcut_label(Command::ToggleAgentPanel).as_deref(),
            Some("⌥⌘B")
        );
    }

    #[test]
    fn only_a_prefix_of_three_letters_may_lead() {
        let b = Browser::default();
        let lead = |q: &str| match_actions(q, &b, None).iter().any(|m| m.leads);
        assert!(lead("new w"));
        assert!(!lead("ne"));
        assert!(!lead("window"));
    }

    #[test]
    fn tool_tips_name_the_shortcut() {
        assert_eq!(tool_tip("Copy URL", Command::CopyUrl), "Copy URL  ⇧⌘C");
        assert_eq!(tool_tip("Edit URL", Command::EditUrl), "Edit URL  ⌘L");
    }

    #[test]
    fn shortcuts_read_like_the_menu() {
        assert_eq!(shortcut_label(Command::CopyUrl).as_deref(), Some("⇧⌘C"));
        assert_eq!(
            shortcut_label(Command::CopyMarkdownUrl).as_deref(),
            Some("⌥⇧⌘C")
        );
        assert_eq!(shortcut_label(Command::RecentTab).as_deref(), Some("⌃⇥"));
        assert_eq!(
            shortcut_label(Command::ToggleCompact).as_deref(),
            Some("⌘B")
        );
    }
}
