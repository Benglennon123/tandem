//! The trail of an agent tab: what was done in it so far, in order, worded for the
//! human. Reading back only, never running again.
//!
//! The broker sends the agent's steps on the page. The chrome adds what it sees
//! itself: the tab opening, a take, and changes of control.

mod script;
mod view;
mod words;

use std::collections::VecDeque;

use tandem_core::trail::Step;
use tandem_core::{Answer, Ask, Control};

pub use view::TrailView;
pub use words::{MAX_QUOTE, words};

/// The most entries a tab keeps. Older ones are dropped and counted.
pub const MAX_ENTRIES: usize = 200;

/// One thing that happened in an agent tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// The agent opened the tab.
    Opened,
    /// The agent took the tab from the human.
    Took,
    /// A step the agent took on the page.
    Agent(Step),
    /// The agent asked for the human, with its reason.
    Asked(String),
    /// The agent waits for the human to approve something, in a few words.
    Approval(String),
    /// The human answered an approval ask.
    Answered {
        /// What was asked.
        ask: Ask,
        /// What the human chose.
        answer: Answer,
    },
    /// The human took over.
    YouTookOver,
    /// The human kept the tab, so the agent cannot take it back.
    YouKept,
    /// Control went back to the agent.
    BackToAgent,
    /// The agent finished or disconnected, and left the tab to the human.
    Done,
}

impl Entry {
    /// The entry a change of control from `from` to `to` adds, if any.
    #[must_use]
    pub fn for_control(from: &Control, to: &Control) -> Option<Self> {
        // Letting the agent take a kept tab back changes nothing on the page.
        if from == to || (*from == Control::Kept && *to == Control::Human) {
            return None;
        }
        Some(match to {
            Control::AwaitingHuman { reason } => Self::Asked(reason.trim().to_owned()),
            Control::AwaitingApproval { ask } => Self::Approval(ask.what.clone()),
            Control::Human => Self::YouTookOver,
            Control::Kept => Self::YouKept,
            Control::Agent => Self::BackToAgent,
        })
    }
}

impl Entry {
    /// The entry as one line. `agent` names the agent.
    #[must_use]
    pub fn line(&self, agent: &str) -> Line {
        let (text, kind) = match self {
            Self::Opened => (format!("{agent} opened this tab"), LineKind::Control),
            Self::Took => (format!("{agent} took this tab from you"), LineKind::Control),
            Self::Agent(step @ Step::Landed { .. }) => (words(step), LineKind::Page),
            Self::Agent(step) => (words(step), LineKind::Step),
            Self::Asked(reason) if reason.is_empty() => {
                ("asked for you".to_owned(), LineKind::Control)
            }
            Self::Asked(reason) => (format!("asked for you: {reason}"), LineKind::Control),
            Self::Approval(what) => (format!("asked you to approve: {what}"), LineKind::Control),
            Self::Answered { ask, answer } => (
                crate::model::approval::answered(ask, *answer),
                LineKind::Control,
            ),
            Self::YouTookOver => ("you took over".to_owned(), LineKind::Control),
            Self::YouKept => ("you kept this tab".to_owned(), LineKind::Control),
            Self::BackToAgent => (format!("back to {agent}"), LineKind::Control),
            Self::Done => (format!("{agent} is done"), LineKind::Control),
        };
        Line { text, kind }
    }
}

/// How a line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// "12 earlier steps", in `ink-3`.
    Earlier,
    /// The page the steps under it were taken on, in `ink`.
    Page,
    /// A step the agent took, in mono `ink-2`.
    Step,
    /// The agent's latest step while it works, in mono and the accent.
    Latest,
    /// A change of control or the tab arriving, in the interface face, `ink-2`.
    Control,
    /// The ask the agent waits on the human to answer, in `ink` with a still
    /// `needs-you` marker. The ask's reason and buttons sit under it.
    Waiting,
}

/// One line of the trail card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// What it says.
    pub text: String,
    /// How it shows.
    pub kind: LineKind,
}

/// What happened in one agent tab, oldest first, at most [`MAX_ENTRIES`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trail {
    entries: VecDeque<Entry>,
    earlier: usize,
}

impl Trail {
    /// Adds an entry. A look or a script again, right after the same one, adds
    /// nothing: the line already says so.
    pub fn push(&mut self, entry: Entry) {
        let again = matches!(
            (&entry, self.entries.back()),
            (
                Entry::Agent(a @ (Step::Read | Step::ReadLogs | Step::ReadPart { .. } | Step::Screenshot { .. } | Step::Ran(_) | Step::TriedTailor)),
                Some(Entry::Agent(b)),
            ) if a == b
        );
        if again {
            return;
        }
        self.entries.push_back(entry);
        while self.entries.len() > MAX_ENTRIES {
            self.entries.pop_front();
            self.earlier += 1;
        }
    }

    /// The newest entry.
    #[must_use]
    pub fn last(&self) -> Option<&Entry> {
        self.entries.back()
    }

    /// The latest step the agent took on the page, not counting where it landed.
    #[must_use]
    pub fn last_step(&self) -> Option<&Step> {
        self.entries.iter().rev().find_map(|e| match e {
            Entry::Agent(Step::Landed { .. }) => None,
            Entry::Agent(step) => Some(step),
            _ => None,
        })
    }

    /// True when nothing has happened yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.earlier == 0
    }

    /// How many steps the agent took, counting ones too old to keep. Arriving on
    /// a page is not a step of its own.
    #[must_use]
    pub fn step_count(&self) -> usize {
        self.earlier
            + self
                .entries
                .iter()
                .filter(|e| matches!(e, Entry::Agent(s) if !matches!(s, Step::Landed { .. })))
                .count()
    }

    /// The card's lines, oldest first. `agent` names the agent, and `working` marks
    /// its latest step in the accent.
    #[must_use]
    pub fn lines(&self, agent: &str, working: bool) -> Vec<Line> {
        let mut out = Vec::with_capacity(self.entries.len() + 1);
        if self.earlier > 0 {
            let steps = if self.earlier == 1 { "step" } else { "steps" };
            out.push(Line {
                text: format!("{} earlier {steps}", self.earlier),
                kind: LineKind::Earlier,
            });
        }
        out.extend(self.entries.iter().map(|entry| entry.line(agent)));
        if working && let Some(last) = out.iter_mut().rev().find(|l| l.kind == LineKind::Step) {
            last.kind = LineKind::Latest;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::trail::Target;

    use super::*;

    fn kinds(lines: &[Line]) -> Vec<LineKind> {
        lines.iter().map(|l| l.kind).collect()
    }

    #[test]
    fn a_trail_reads_in_order_with_pages_as_headings() {
        let mut trail = Trail::default();
        trail.push(Entry::Opened);
        trail.push(Entry::Agent(Step::Went {
            to: "en.wikipedia.org/wiki/Main_Page".into(),
        }));
        trail.push(Entry::Agent(Step::Landed {
            title: "Wikipedia".into(),
            place: "en.wikipedia.org/wiki/Main_Page".into(),
        }));
        trail.push(Entry::Agent(Step::Read));
        trail.push(Entry::Agent(Step::Read));
        trail.push(Entry::Agent(Step::Clicked {
            target: Some(Target::new("link", "History")),
        }));
        trail.push(Entry::Agent(Step::Read));
        let lines = trail.lines("claude", true);
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "claude opened this tab",
                "went to en.wikipedia.org/wiki/Main_Page",
                "Wikipedia",
                "read the page",
                "clicked History",
                "read the page",
            ]
        );
        assert_eq!(
            kinds(&lines),
            [
                LineKind::Control,
                LineKind::Step,
                LineKind::Page,
                LineKind::Step,
                LineKind::Step,
                LineKind::Latest,
            ]
        );
        assert_eq!(kinds(&trail.lines("claude", false))[5], LineKind::Step);
    }

    #[test]
    fn old_entries_go_and_are_counted() {
        let mut trail = Trail::default();
        assert!(trail.is_empty());
        for i in 0..MAX_ENTRIES + 12 {
            let to = format!("example.com/{i}");
            trail.push(Entry::Agent(Step::Went { to }));
        }
        let lines = trail.lines("claude", false);
        assert_eq!(lines.len(), MAX_ENTRIES + 1);
        assert_eq!(lines[0].text, "12 earlier steps");
        assert_eq!(lines[0].kind, LineKind::Earlier);
        assert_eq!(lines[1].text, "went to example.com/12");
    }

    #[test]
    fn the_browser_fills_an_agent_tabs_trail() {
        let mut b = crate::model::Browser::default();
        let tab = b.open_agent_tab("claude", "https://example.com/", "Example");
        b.push_step(tab, Step::Read).unwrap();
        b.set_control(tab, Control::Human).unwrap();
        b.set_control(tab, Control::Human).unwrap();
        b.set_control(tab, Control::Agent).unwrap();
        let agent = b.tab(tab).unwrap().agent.clone().unwrap();
        let text: Vec<String> = agent
            .trail
            .lines(&agent.name, false)
            .into_iter()
            .map(|l| l.text)
            .collect();
        assert_eq!(
            text,
            [
                "claude opened this tab",
                "read the page",
                "you took over",
                "back to claude"
            ]
        );

        let yours = b.open_tab("https://example.org/", "Yours");
        assert!(b.push_step(yours, Step::Read).is_err());
        b.take_for_agent(yours, "codex").unwrap();
        let taken = b.tab(yours).unwrap().agent.clone().unwrap();
        assert_eq!(
            taken.trail.lines("codex", false)[0].text,
            "codex took this tab from you"
        );
        // Given back, the tab is the human's again and its trail goes.
        assert!(b.give_back(yours));
        assert!(b.tab(yours).unwrap().agent.is_none());
    }

    #[test]
    fn control_changes_read_as_who_has_the_tab() {
        let wait = Control::AwaitingHuman {
            reason: " sign in ".into(),
        };
        assert_eq!(Entry::for_control(&Control::Agent, &Control::Agent), None);
        assert_eq!(
            Entry::for_control(&Control::Agent, &wait),
            Some(Entry::Asked("sign in".into()))
        );
        assert_eq!(
            Entry::for_control(&wait, &Control::Human),
            Some(Entry::YouTookOver)
        );
        assert_eq!(
            Entry::for_control(&Control::Human, &Control::Agent),
            Some(Entry::BackToAgent)
        );
        let mut trail = Trail::default();
        trail.push(Entry::Asked(String::new()));
        trail.push(Entry::Asked("sign in".into()));
        trail.push(Entry::BackToAgent);
        let text: Vec<String> = trail
            .lines("codex", true)
            .into_iter()
            .map(|l| l.text)
            .collect();
        assert_eq!(
            text,
            ["asked for you", "asked for you: sign in", "back to codex"]
        );
    }

    #[test]
    fn an_answer_replaces_back_to_the_agent() {
        let ask = tandem_core::Ask {
            kind: tandem_core::AskKind::Commit,
            what: "click \"Complete booking\"".into(),
            site: "opentable.co.uk".into(),
            payment: false,
        };
        let waits = Control::AwaitingApproval { ask: ask.clone() };
        let mut b = crate::model::Browser::default();
        let tab = b.open_agent_tab("claude", "https://example.com/", "Example");
        // Nothing to answer yet.
        assert!(!b.answer_approval(tab, Answer::Once));
        b.set_control(tab, waits.clone()).unwrap();
        let agent = b.tab(tab).unwrap().agent.clone().unwrap();
        assert_eq!(agent.open_ask(), Some(&ask));
        let lines = agent.lines(false);
        let last = lines.last().unwrap();
        assert_eq!(
            last.text,
            "asked you to approve: click \"Complete booking\""
        );
        assert_eq!(last.kind, LineKind::Waiting);

        // The ask goes as soon as the human answers, before the broker moves on.
        assert!(b.answer_approval(tab, Answer::Once));
        assert!(!b.answer_approval(tab, Answer::Deny));
        let agent = b.tab(tab).unwrap().agent.clone().unwrap();
        assert_eq!(agent.open_ask(), None);
        b.set_control(tab, Control::Agent).unwrap();
        // The next ask is open again, and taking over is still said plainly.
        b.set_control(tab, waits).unwrap();
        assert!(b.answer_approval(tab, Answer::Deny));
        b.set_control(tab, Control::Agent).unwrap();
        b.set_control(tab, Control::Human).unwrap();
        let agent = b.tab(tab).unwrap().agent.clone().unwrap();
        let text: Vec<String> = agent.lines(false).into_iter().map(|l| l.text).collect();
        assert_eq!(
            text[1..],
            [
                "asked you to approve: click \"Complete booking\"",
                "you allowed: click \"Complete booking\"",
                "asked you to approve: click \"Complete booking\"",
                "you didn't allow it",
                "you took over",
            ]
        );
        assert!(text.iter().all(|t| t != "back to claude"));
    }

    #[test]
    fn a_done_tab_has_no_open_ask() {
        let mut agent = crate::model::AgentTab::new("claude", false);
        agent.control = Control::AwaitingApproval {
            ask: tandem_core::Ask {
                kind: tandem_core::AskKind::Commit,
                what: "click \"Pay\"".into(),
                site: "shop.example".into(),
                payment: true,
            },
        };
        assert!(agent.open_ask().is_some());
        agent.done = true;
        assert_eq!(agent.open_ask(), None);
    }

    #[test]
    fn steps_are_counted_without_pages_or_changes_of_hands() {
        let mut trail = Trail::default();
        assert_eq!(trail.step_count(), 0);
        trail.push(Entry::Opened);
        trail.push(Entry::Agent(Step::Read));
        trail.push(Entry::Agent(Step::Landed {
            title: "Wikipedia".into(),
            place: "en.wikipedia.org".into(),
        }));
        trail.push(Entry::YouTookOver);
        trail.push(Entry::Agent(Step::Clicked { target: None }));
        assert_eq!(trail.step_count(), 2);
    }
}
