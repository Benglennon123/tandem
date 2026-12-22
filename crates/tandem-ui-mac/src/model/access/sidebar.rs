//! What VoiceOver says about the sidebar's rows, tiles and space row.

use tandem_core::Control;

use super::{Access, join};
use crate::model::{AgentTab, Tab};

/// How an agent's tab is going, in the words of its status line: whose tab it
/// is, then its state. "claude's tab, needs you, confirm the payment".
#[must_use]
pub fn agent_state(agent: &AgentTab) -> String {
    let state = match &agent.control {
        _ if agent.done => "done".to_owned(),
        Control::AwaitingHuman { reason } if !reason.trim().is_empty() => {
            format!("needs you, {}", reason.trim())
        }
        Control::AwaitingHuman { .. } => "needs you".to_owned(),
        Control::AwaitingApproval { ask } => format!("needs you, {}", lower_first(&ask.status())),
        Control::Agent => "working".to_owned(),
        Control::Human => "you have control".to_owned(),
        Control::Kept => "kept by you".to_owned(),
    };
    format!("{}'s tab, {state}", agent.name)
}

/// The facts a tab row shows that are not on the tab itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowState {
    /// The tab is the space's shown tab.
    pub selected: bool,
    /// The tab sits among the pinned tabs.
    pub pinned: bool,
    /// The row shows its spinner.
    pub loading: bool,
    /// The tab is in a split.
    pub split: bool,
}

/// A tab row: its title, then what matters about it now.
#[must_use]
pub fn tab_row(tab: &Tab, state: RowState) -> Access {
    let title = tab.display_title();
    let agent = tab.agent.as_ref().map(agent_state);
    let label = join([
        title.as_str(),
        agent.as_deref().unwrap_or(""),
        if state.pinned { "pinned" } else { "" },
        if state.split { "in split view" } else { "" },
        if tab.left_pinned_page() {
            "away from its pinned page"
        } else {
            ""
        },
        if state.loading { "loading" } else { "" },
        audio(tab),
    ]);
    Access::tab(label, state.selected)
}

/// An Essentials tile: the page title, and whether it left its pinned page.
#[must_use]
pub fn essential(tab: &Tab, selected: bool) -> Access {
    let title = tab.display_title();
    let label = join([
        title.as_str(),
        "essential",
        if tab.left_pinned_page() {
            "away from its pinned page"
        } else {
            ""
        },
        audio(tab),
    ]);
    Access::tab(label, selected)
}

/// A folder header: its name and how many tabs it holds.
#[must_use]
pub fn folder(name: &str, tabs: usize, collapsed: bool) -> Access {
    let name = if name.trim().is_empty() {
        "New folder"
    } else {
        name
    };
    Access::disclosure(join([name, &count(tabs, "tab", "tabs")]), !collapsed)
}

/// The "New tab" row.
#[must_use]
pub fn new_tab() -> Access {
    Access::button("New tab")
}

/// The "Clear" at the end of the tabs hairline.
#[must_use]
pub fn clear() -> Access {
    Access::button("Clear tabs")
        .with_help("Closes your tabs in this space. Reopen closed tab brings them back.")
}

/// A space dot.
#[must_use]
pub fn space_dot(name: &str, active: bool) -> Access {
    Access::tab(join([name, "space"]), active)
}

/// The "+" that makes a new space.
#[must_use]
pub fn new_space() -> Access {
    Access::button("New space")
}

/// The Closed row at the end of the tab list.
#[must_use]
pub fn closed_row(closed: usize, open: bool) -> Access {
    Access::disclosure(join(["Closed tabs", &closed.to_string()]), open)
}

/// "1 tab", "3 tabs".
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Whether a tab makes sound, in words, or nothing.
fn audio(tab: &Tab) -> &'static str {
    match (tab.audio.muted, tab.audio.playing) {
        (true, _) => "muted",
        (false, true) => "playing sound",
        (false, false) => "",
    }
}

/// `text` with its first letter in lower case, to sit mid-sentence.
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_lowercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use tandem_core::{Ask, AskKind};

    use super::super::{Role, assert_good_label};
    use super::*;
    use crate::model::tab::TabAudio;

    fn tab(title: &str) -> Tab {
        Tab::new("https://mail.example/inbox", title)
    }

    fn agent_tab(control: Control) -> Tab {
        let mut t = tab("Inbox");
        let mut agent = AgentTab::new("claude", false);
        agent.control = control;
        t.agent = Some(agent);
        t
    }

    #[test]
    fn a_tab_says_its_title_and_what_matters() {
        let t = tab("Inbox");
        let plain = tab_row(&t, RowState::default());
        assert_eq!(plain.label, "Inbox");
        assert_eq!(plain.role, Role::Tab);
        let busy = tab_row(
            &t,
            RowState {
                selected: true,
                pinned: true,
                loading: true,
                split: true,
            },
        );
        assert_eq!(busy.label, "Inbox, pinned, in split view, loading");
        assert!(busy.selected);
    }

    #[test]
    fn an_untitled_tab_says_its_site() {
        let access = tab_row(&tab(""), RowState::default());
        assert_eq!(access.label, "mail.example");
    }

    #[test]
    fn sound_is_said() {
        let mut t = tab("Radio");
        t.audio = TabAudio {
            playing: true,
            muted: false,
        };
        assert_eq!(
            tab_row(&t, RowState::default()).label,
            "Radio, playing sound"
        );
        t.audio.muted = true;
        assert_eq!(tab_row(&t, RowState::default()).label, "Radio, muted");
    }

    #[test]
    fn agent_tabs_say_whose_they_are_and_how_they_go() {
        let say = |c: Control| tab_row(&agent_tab(c), RowState::default()).label;
        assert_eq!(say(Control::Agent), "Inbox, claude's tab, working");
        assert_eq!(say(Control::Human), "Inbox, claude's tab, you have control");
        assert_eq!(
            say(Control::AwaitingHuman {
                reason: " sign in ".into()
            }),
            "Inbox, claude's tab, needs you, sign in"
        );
        assert_eq!(
            say(Control::AwaitingHuman { reason: " ".into() }),
            "Inbox, claude's tab, needs you"
        );
        let ask = Ask {
            kind: AskKind::Commit,
            what: "click \"Send\"".into(),
            site: "mail.example".into(),
            payment: false,
        };
        assert_eq!(
            say(Control::AwaitingApproval { ask }),
            "Inbox, claude's tab, needs you, approve: click \"Send\""
        );
        let mut done = agent_tab(Control::Agent);
        if let Some(a) = done.agent.as_mut() {
            a.done = true;
        }
        assert_eq!(
            tab_row(&done, RowState::default()).label,
            "Inbox, claude's tab, done"
        );
    }

    #[test]
    fn folders_count_their_tabs() {
        let open = folder("Work", 1, false);
        assert_eq!(open.label, "Work, 1 tab");
        assert!(open.expanded);
        assert_eq!(open.role, Role::Disclosure);
        assert_eq!(folder("", 3, true).label, "New folder, 3 tabs");
        assert!(!folder("Work", 3, true).expanded);
    }

    #[test]
    fn every_sidebar_item_has_a_good_label() {
        let t = tab("Inbox");
        let all = [
            tab_row(&t, RowState::default()),
            tab_row(&tab(""), RowState::default()),
            tab_row(&agent_tab(Control::Agent), RowState::default()),
            essential(&t, true),
            folder("Work", 2, false),
            folder(" ", 0, true),
            new_tab(),
            clear(),
            space_dot("Personal", true),
            new_space(),
            closed_row(4, false),
        ];
        for access in &all {
            assert_good_label(access);
        }
        assert_eq!(essential(&t, true).role, Role::Tab);
        assert_eq!(space_dot("Work", false).label, "Work, space");
        assert_eq!(closed_row(4, true).label, "Closed tabs, 4");
        assert_eq!(new_tab().role, Role::Button);
    }
}
