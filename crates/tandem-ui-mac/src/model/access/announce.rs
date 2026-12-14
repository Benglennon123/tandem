//! What VoiceOver says out loud about agents, unasked.
//!
//! Only what the human needs to know: an agent waits on them, or an agent is
//! done. Never each step, and never their own actions.

use std::collections::HashMap;

use tandem_core::{Control, TabId};

use crate::model::AgentTab;

/// How urgently VoiceOver should say an [`Announcement`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    /// Said at once, cutting in.
    Now,
    /// Said after what VoiceOver is saying.
    Polite,
}

/// One thing to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    /// The words.
    pub text: String,
    /// How urgently.
    pub urgency: Urgency,
}

/// Where an agent's tab stands, as far as announcing goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Busy,
    NeedsYou,
    Done,
}

impl Phase {
    fn of(agent: &AgentTab) -> Self {
        if agent.done {
            return Self::Done;
        }
        match agent.control {
            Control::AwaitingHuman { .. } | Control::AwaitingApproval { .. } => Self::NeedsYou,
            Control::Agent | Control::Human | Control::Kept => Self::Busy,
        }
    }
}

/// Remembers where each agent tab stood, and says when one starts to need you
/// or finishes.
#[derive(Debug, Default)]
pub struct Announcer {
    seen: HashMap<TabId, Phase>,
}

impl Announcer {
    /// Looks at every agent tab of a window, with its title, and returns what to
    /// say about the ones that changed. Tabs that are gone are forgotten.
    pub fn update<'a>(
        &mut self,
        tabs: impl IntoIterator<Item = (TabId, &'a str, &'a AgentTab)>,
    ) -> Vec<Announcement> {
        let mut out = Vec::new();
        let mut seen = HashMap::new();
        for (id, title, agent) in tabs {
            let now = Phase::of(agent);
            let before = self.seen.get(&id).copied();
            if before != Some(now)
                && let Some(said) = say(before, now, title, agent)
            {
                out.push(said);
            }
            seen.insert(id, now);
        }
        self.seen = seen;
        out
    }
}

/// What to say when a tab goes from `before` to `now`. A tab first seen done is
/// not news. A tab first seen waiting on you is.
fn say(before: Option<Phase>, now: Phase, title: &str, agent: &AgentTab) -> Option<Announcement> {
    let title = title.trim();
    let at = if title.is_empty() {
        String::new()
    } else {
        format!(" in {title}")
    };
    match now {
        Phase::NeedsYou => {
            let why = match &agent.control {
                Control::AwaitingHuman { reason } if !reason.trim().is_empty() => {
                    format!(": {}", reason.trim())
                }
                Control::AwaitingApproval { ask } => format!(": {}", ask.status()),
                _ => String::new(),
            };
            Some(Announcement {
                text: format!("{} needs you{at}{why}", agent.name),
                urgency: Urgency::Now,
            })
        }
        Phase::Done if before.is_some() => Some(Announcement {
            text: format!("{} is done{at}", agent.name),
            urgency: Urgency::Polite,
        }),
        Phase::Done | Phase::Busy => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(control: Control, done: bool) -> AgentTab {
        let mut a = AgentTab::new("claude", false);
        a.control = control;
        a.done = done;
        a
    }

    fn texts(said: &[Announcement]) -> Vec<&str> {
        said.iter().map(|a| a.text.as_str()).collect()
    }

    #[test]
    fn working_and_taking_over_are_never_said() {
        let mut ann = Announcer::default();
        let id = TabId::new();
        assert!(
            ann.update([(id, "Inbox", &agent(Control::Agent, false))])
                .is_empty()
        );
        assert!(
            ann.update([(id, "Inbox", &agent(Control::Human, false))])
                .is_empty()
        );
        assert!(
            ann.update([(id, "Inbox", &agent(Control::Agent, false))])
                .is_empty()
        );
    }

    #[test]
    fn needing_you_is_said_at_once_and_only_once() {
        let mut ann = Announcer::default();
        let id = TabId::new();
        ann.update([(id, "Inbox", &agent(Control::Agent, false))]);
        let waiting = agent(
            Control::AwaitingHuman {
                reason: "sign in".into(),
            },
            false,
        );
        let said = ann.update([(id, "Inbox", &waiting)]);
        assert_eq!(texts(&said), ["claude needs you in Inbox: sign in"]);
        assert_eq!(said[0].urgency, Urgency::Now);
        assert!(ann.update([(id, "Inbox", &waiting)]).is_empty());
    }

    #[test]
    fn a_new_tab_already_waiting_is_said() {
        let mut ann = Announcer::default();
        let waiting = agent(
            Control::AwaitingHuman {
                reason: String::new(),
            },
            false,
        );
        let said = ann.update([(TabId::new(), "", &waiting)]);
        assert_eq!(texts(&said), ["claude needs you"]);
    }

    #[test]
    fn done_is_said_politely_once() {
        let mut ann = Announcer::default();
        let id = TabId::new();
        ann.update([(id, "Report", &agent(Control::Agent, false))]);
        let said = ann.update([(id, "Report", &agent(Control::Human, true))]);
        assert_eq!(texts(&said), ["claude is done in Report"]);
        assert_eq!(said[0].urgency, Urgency::Polite);
        assert!(
            ann.update([(id, "Report", &agent(Control::Human, true))])
                .is_empty()
        );
        // A tab first seen done, as after moving windows, is not news.
        assert!(
            ann.update([(TabId::new(), "Old", &agent(Control::Human, true))])
                .is_empty()
        );
    }

    #[test]
    fn closed_tabs_are_forgotten() {
        let mut ann = Announcer::default();
        let id = TabId::new();
        let waiting = agent(
            Control::AwaitingHuman {
                reason: String::new(),
            },
            false,
        );
        ann.update([(id, "Inbox", &waiting)]);
        ann.update(std::iter::empty());
        assert_eq!(ann.update([(id, "Inbox", &waiting)]).len(), 1);
    }
}
