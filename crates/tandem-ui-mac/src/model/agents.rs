//! Agent tabs: kept together by the agent that owns them, and the status line
//! each one shows under its title.

use tandem_core::{Control, TabId};

use super::AgentTab;

/// Splits a list of agent tabs into runs that share an agent, in order.
/// `agent_of` names a tab's agent. A tab with no agent starts its own run.
#[must_use]
pub fn runs<'a, 'n>(
    tabs: &'a [TabId],
    agent_of: impl Fn(TabId) -> Option<&'n str>,
) -> Vec<&'a [TabId]> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..tabs.len() {
        let same = match (agent_of(tabs[i - 1]), agent_of(tabs[i])) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        if !same {
            out.push(&tabs[start..i]);
            start = i;
        }
    }
    if start < tabs.len() {
        out.push(&tabs[start..]);
    }
    out
}

/// Where a new tab for `agent` goes in the agent list: after that agent's last
/// tab, so its tabs stay together, or at the end.
#[must_use]
pub fn insert_index<'n>(
    tabs: &[TabId],
    agent: &str,
    agent_of: impl Fn(TabId) -> Option<&'n str>,
) -> usize {
    tabs.iter()
        .rposition(|t| agent_of(*t) == Some(agent))
        .map_or(tabs.len(), |i| i + 1)
}

/// What an agent's group header says about its tabs as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupState {
    /// At least one tab waits on the human. This wins over everything.
    NeedsYou,
    /// The agent drives at least one tab.
    Working,
    /// The human holds every tab.
    Yours,
}

impl GroupState {
    /// Sums up the controls of one agent's tabs.
    #[must_use]
    pub fn of<'c>(controls: impl IntoIterator<Item = &'c Control>) -> Self {
        let mut state = Self::Yours;
        for control in controls {
            match control {
                Control::AwaitingHuman { .. } | Control::AwaitingApproval { .. } => {
                    return Self::NeedsYou;
                }
                Control::Agent => state = Self::Working,
                Control::Human | Control::Kept => {}
            }
        }
        state
    }

    /// The header's status line, in sentence case.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs you",
            Self::Working => "working",
            Self::Yours => "you have it",
        }
    }
}

/// A tab the human keeps, in a status line.
pub const KEPT: &str = "kept by you";

/// The mono line under an agent tab's title: the agent's name, then how the
/// tab is going. A tab waiting on you says why, when the agent gave a reason. A
/// tab the agent left says it is done.
#[must_use]
pub fn status_line(agent: &AgentTab) -> String {
    let state = match &agent.control {
        _ if agent.done => "done".to_owned(),
        Control::AwaitingHuman { reason } if !reason.trim().is_empty() => reason.trim().to_owned(),
        Control::AwaitingApproval { ask } => ask.status(),
        Control::Kept => KEPT.to_owned(),
        control => GroupState::of([control]).label().to_owned(),
    };
    format!("{} · {state}", agent.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 4] = ["claude", "claude", "codex", "claude"];

    fn ids(n: usize) -> Vec<TabId> {
        (0..n).map(|_| TabId::new()).collect()
    }

    /// Names each tab by its place in `tabs`, from `NAMES`.
    fn namer(tabs: &[TabId]) -> impl Fn(TabId) -> Option<&'static str> + '_ {
        move |t| tabs.iter().position(|x| *x == t).map(|i| NAMES[i])
    }

    #[test]
    fn runs_split_where_the_agent_changes() {
        let tabs = ids(4);
        let r = runs(&tabs, namer(&tabs));
        assert_eq!(r, vec![&tabs[0..2], &tabs[2..3], &tabs[3..4]]);
        assert!(runs(&[], namer(&tabs)).is_empty());
    }

    #[test]
    fn new_tabs_join_their_agent() {
        let tabs = ids(3);
        assert_eq!(insert_index(&tabs, "claude", namer(&tabs)), 2);
        assert_eq!(insert_index(&tabs, "codex", namer(&tabs)), 3);
        assert_eq!(insert_index(&tabs, "gemini", namer(&tabs)), 3);
    }

    #[test]
    fn needs_you_wins_then_working() {
        let wait = Control::AwaitingHuman {
            reason: "sign in".into(),
        };
        assert_eq!(
            GroupState::of(&[Control::Agent, wait, Control::Human]),
            GroupState::NeedsYou
        );
        assert_eq!(
            GroupState::of(&[Control::Human, Control::Agent]),
            GroupState::Working
        );
        assert_eq!(GroupState::of(&[Control::Human]), GroupState::Yours);
        assert_eq!(GroupState::NeedsYou.label(), "needs you");
    }

    fn agent(name: &str, control: Control) -> AgentTab {
        AgentTab {
            control,
            ..AgentTab::new(name, false)
        }
    }

    #[test]
    fn the_status_line_names_the_agent_then_the_state() {
        assert_eq!(
            status_line(&agent("claude", Control::Agent)),
            "claude · working"
        );
        assert_eq!(
            status_line(&agent("codex", Control::Human)),
            "codex · you have it"
        );
        let wait = |reason: &str| Control::AwaitingHuman {
            reason: reason.into(),
        };
        assert_eq!(
            status_line(&agent("claude", wait(" needs a code "))),
            "claude · needs a code"
        );
        assert_eq!(
            status_line(&agent("claude", wait("  "))),
            "claude · needs you"
        );
        let done = AgentTab {
            done: true,
            ..agent("claude", Control::Human)
        };
        assert_eq!(status_line(&done), "claude · done");
    }
}
