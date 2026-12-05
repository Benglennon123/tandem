//! One line of an agent's history, and how it is kept in the profile.

use std::time::{SystemTime, UNIX_EPOCH};

use tandem_core::TabId;
use tandem_history::AgentLine;

use crate::model::trail::{Line, LineKind};

/// How a history line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryKind {
    /// The page the steps under it were taken on, in the interface face, `ink`.
    Page,
    /// A step the agent took, in mono `ink-2`.
    Step,
    /// A change of hands, or the human's own act, in the interface face, `ink-2`.
    Control,
    /// The end of a run: how long it took and whether it threw.
    Run,
}

impl HistoryKind {
    /// Its word in the profile.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Step => "step",
            Self::Control => "control",
            Self::Run => "run",
        }
    }

    /// The kind a word in the profile names. An unknown word reads as a step.
    #[must_use]
    pub fn from_word(word: &str) -> Self {
        match word {
            "page" => Self::Page,
            "control" => Self::Control,
            "run" => Self::Run,
            _ => Self::Step,
        }
    }
}

/// One thing an agent did, worded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLine {
    /// When.
    pub at: SystemTime,
    /// The run it belongs to, from 1, or 0 between runs.
    pub run: u32,
    /// The tab it happened in, if it is still known. Lines from the profile have none.
    pub tab: Option<TabId>,
    /// How it shows.
    pub kind: HistoryKind,
    /// What it says.
    pub text: String,
}

impl HistoryLine {
    /// A line with no time, run or tab yet.
    #[must_use]
    pub fn new(kind: HistoryKind, text: impl Into<String>) -> Self {
        Self {
            at: UNIX_EPOCH,
            run: 0,
            tab: None,
            kind,
            text: text.into(),
        }
    }

    /// The line as the profile keeps it.
    #[must_use]
    pub fn to_stored(&self) -> AgentLine {
        AgentLine {
            at: self.at,
            run: self.run,
            tab: self.tab.map(|t| t.to_string()),
            kind: self.kind.word().to_owned(),
            text: self.text.clone(),
        }
    }

    /// A line the profile kept. Its tab is gone, so it has none.
    #[must_use]
    pub fn from_stored(line: &AgentLine) -> Self {
        Self {
            at: line.at,
            run: line.run,
            tab: None,
            kind: HistoryKind::from_word(&line.kind),
            text: line.text.clone(),
        }
    }
}

impl From<Line> for HistoryLine {
    fn from(line: Line) -> Self {
        let kind = match line.kind {
            LineKind::Page => HistoryKind::Page,
            LineKind::Control | LineKind::Waiting | LineKind::Earlier => HistoryKind::Control,
            LineKind::Step | LineKind::Latest => HistoryKind::Step,
        };
        Self::new(kind, line.text)
    }
}

/// How a run's end reads: `6 s`, `under a second`, or with `, failed` when it threw.
#[must_use]
pub(super) fn run_text(ok: bool, ms: u64) -> String {
    let took = if ms < 1_000 {
        "under a second".to_owned()
    } else if ms < 60_000 {
        format!("{} s", ms / 1_000)
    } else {
        format!("{} min", ms / 60_000)
    };
    if ok { took } else { format!("{took}, failed") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_survive_the_profile() {
        for kind in [
            HistoryKind::Page,
            HistoryKind::Step,
            HistoryKind::Control,
            HistoryKind::Run,
        ] {
            assert_eq!(HistoryKind::from_word(kind.word()), kind);
        }
        assert_eq!(HistoryKind::from_word("later"), HistoryKind::Step);
        let line = HistoryLine {
            tab: Some(TabId::new()),
            run: 2,
            ..HistoryLine::new(HistoryKind::Page, "Wikipedia")
        };
        let back = HistoryLine::from_stored(&line.to_stored());
        assert_eq!(back.tab, None);
        assert_eq!(
            (back.run, back.kind, back.text.as_str()),
            (2, HistoryKind::Page, "Wikipedia")
        );
    }

    #[test]
    fn runs_read_how_long_they_took() {
        assert_eq!(run_text(true, 300), "under a second");
        assert_eq!(run_text(true, 6_400), "6 s");
        assert_eq!(run_text(false, 125_000), "2 min, failed");
    }
}
