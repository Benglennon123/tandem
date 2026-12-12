//! A chat with an agent in its panel: what the human asked, what the agent said,
//! and the runs between, folded to one card each. One per tab. Plain data, so it is
//! tested here. Running the agent is `tandem-chat`. See ADR 0081.

use tandem_chat::Event;

/// Placeholder in the ask box.
pub const PLACEHOLDER: &str = "Ask Claude…";
/// The chip that says the agent works in this tab.
pub const THIS_TAB: &str = "This tab";
/// Which agent runs the chat, under the ask box.
pub const RUNS_ON: &str = "Claude Code";
/// The two views under the panel's hairline.
pub const STEPS: &str = "Steps";
/// See [`STEPS`].
pub const CHAT: &str = "Chat";
/// Shown when `claude` is not on this Mac.
pub const NO_CLAUDE: &str = "Chat needs Claude Code on this Mac. Install it, sign in once, \
     then ask again.";
/// The most characters of a question the steps quote.
pub const QUOTE_CHARS: usize = 80;

/// Which view the panel shows under its hairline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// Every step, as the panel always showed.
    #[default]
    Steps,
    /// The conversation.
    Chat,
}

/// Where the chat is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Phase {
    /// Waiting for the human.
    #[default]
    Idle,
    /// The agent is working on the last ask.
    Working,
    /// The agent stopped with a problem, worded for the human.
    Failed(String),
}

/// One thing in the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Turn {
    You(String),
    Said(String),
    Run(Vec<String>),
}

/// One row of the Chat view, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatRow {
    /// What the human asked, on `wash`, right.
    You(String),
    /// What the agent said, in ink, beside its mark.
    Said(String),
    /// A run folded to one card: its latest step, and how many.
    Run {
        /// Its latest step, worded as in the steps.
        latest: String,
        /// How many steps.
        steps: usize,
        /// It is running now: the accent, breathing.
        live: bool,
    },
    /// The agent is thinking and has not acted yet.
    Thinking,
    /// The agent stopped with a problem.
    Problem(String),
}

/// One tab's chat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chat {
    turns: Vec<Turn>,
    phase: Phase,
    /// What it cost so far on the human's plan, in millionths of a US dollar.
    cost_micros: Option<u64>,
}

impl Chat {
    /// Where the chat is.
    #[must_use]
    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// True when the human can send.
    #[must_use]
    pub fn can_ask(&self) -> bool {
        self.phase != Phase::Working
    }

    /// True before the first ask.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    /// How many times the human asked, for the Chat tab's count.
    #[must_use]
    pub fn asks(&self) -> usize {
        self.turns
            .iter()
            .filter(|t| matches!(t, Turn::You(_)))
            .count()
    }

    /// What the chat cost so far, in millionths of a US dollar.
    #[must_use]
    pub fn cost_micros(&self) -> Option<u64> {
        self.cost_micros
    }

    /// The human asks. Returns the trimmed text to send, or `None` when there is
    /// nothing to send or the agent is still working.
    pub fn ask(&mut self, text: &str) -> Option<String> {
        let text = text.trim();
        if text.is_empty() || !self.can_ask() {
            return None;
        }
        self.turns.push(Turn::You(text.to_owned()));
        self.phase = Phase::Working;
        Some(text.to_owned())
    }

    /// A step the agent took in the tab, worded as in the steps. Only steps while
    /// the chat works join a run.
    pub fn step(&mut self, line: String) {
        if self.phase != Phase::Working {
            return;
        }
        match self.turns.last_mut() {
            Some(Turn::Run(steps)) => steps.push(line),
            _ => self.turns.push(Turn::Run(vec![line])),
        }
    }

    /// Takes in what the agent said or did.
    pub fn event(&mut self, event: &Event) {
        match event {
            Event::Started { .. } | Event::Tool(_) => {}
            Event::Text(text) => match self.turns.last_mut() {
                Some(Turn::Said(said)) => {
                    said.push_str("\n\n");
                    said.push_str(text);
                }
                _ => self.turns.push(Turn::Said(text.clone())),
            },
            Event::Done { cost_usd, error } => {
                if let Some(c) = cost_usd {
                    // Each result carries the session's total so far.
                    let micros = (c * 1_000_000.0).round();
                    if micros.is_finite() && micros >= 0.0 {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let micros = micros as u64;
                        self.cost_micros = Some(micros);
                    }
                }
                self.phase = match error {
                    Some(e) => Phase::Failed(problem(e)),
                    None => Phase::Idle,
                };
            }
        }
    }

    /// The agent's process ended. A chat still working failed.
    pub fn ended(&mut self) {
        if self.phase == Phase::Working {
            self.phase = Phase::Failed("The agent stopped.".to_owned());
        }
    }

    /// The agent could not start, worded for the human.
    pub fn failed(&mut self, why: impl Into<String>) {
        self.phase = Phase::Failed(why.into());
    }

    /// The rows of the Chat view.
    #[must_use]
    pub fn rows(&self) -> Vec<ChatRow> {
        let working = self.phase == Phase::Working;
        let last = self.turns.len().saturating_sub(1);
        let mut rows: Vec<ChatRow> = self
            .turns
            .iter()
            .enumerate()
            .map(|(i, turn)| match turn {
                Turn::You(t) => ChatRow::You(t.clone()),
                Turn::Said(t) => ChatRow::Said(t.clone()),
                Turn::Run(steps) => ChatRow::Run {
                    latest: steps.last().cloned().unwrap_or_default(),
                    steps: steps.len(),
                    live: working && i == last,
                },
            })
            .collect();
        if working && matches!(self.turns.last(), Some(Turn::You(_))) {
            rows.push(ChatRow::Thinking);
        }
        if let Phase::Failed(why) = &self.phase {
            rows.push(ChatRow::Problem(why.clone()));
        }
        rows
    }
}

/// A failure from the agent, in the human's words.
fn problem(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("login") || lower.contains("logged in") || lower.contains("auth") {
        "Claude Code isn't signed in. Run claude once in Terminal to sign in.".to_owned()
    } else if lower.contains("max_turns") {
        "The agent took too many steps and stopped.".to_owned()
    } else {
        format!("The agent stopped: {error}")
    }
}

/// A question as the steps quote it: one line, at most [`QUOTE_CHARS`], cut at a
/// word with an ellipsis.
#[must_use]
pub fn quote(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= QUOTE_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(QUOTE_CHARS).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(error: Option<&str>) -> Event {
        Event::Done {
            cost_usd: Some(0.02),
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn an_ask_then_steps_then_a_reply() {
        let mut c = Chat::default();
        assert_eq!(
            c.ask("  which is cheapest?  "),
            Some("which is cheapest?".into())
        );
        assert!(!c.can_ask());
        assert_eq!(
            c.rows(),
            [ChatRow::You("which is cheapest?".into()), ChatRow::Thinking]
        );
        c.step("read the page".into());
        c.step("clicked Sort by price".into());
        assert_eq!(
            c.rows()[1],
            ChatRow::Run {
                latest: "clicked Sort by price".into(),
                steps: 2,
                live: true
            }
        );
        c.event(&Event::Text("The 07:10 at €84.".into()));
        c.event(&done(None));
        assert!(c.can_ask());
        assert_eq!(
            c.rows(),
            [
                ChatRow::You("which is cheapest?".into()),
                ChatRow::Run {
                    latest: "clicked Sort by price".into(),
                    steps: 2,
                    live: false
                },
                ChatRow::Said("The 07:10 at €84.".into()),
            ]
        );
        assert_eq!(c.asks(), 1);
        assert_eq!(c.cost_micros(), Some(20_000));
    }

    #[test]
    fn a_second_ask_gets_its_own_run() {
        let mut c = Chat::default();
        c.ask("one");
        c.step("read the page".into());
        c.event(&Event::Text("done".into()));
        c.event(&done(None));
        c.ask("two");
        c.step("read the page".into());
        assert!(matches!(
            c.rows().last(),
            Some(ChatRow::Run { live: true, .. })
        ));
    }

    #[test]
    fn nothing_is_sent_while_working_or_blank() {
        let mut c = Chat::default();
        assert_eq!(c.ask("   "), None);
        c.ask("one");
        assert_eq!(c.ask("two"), None);
        assert_eq!(c.asks(), 1);
    }

    #[test]
    fn steps_outside_a_chat_stay_out() {
        let mut c = Chat::default();
        c.step("read the page".into());
        assert!(c.is_empty());
    }

    #[test]
    fn text_in_pieces_joins_into_one_reply() {
        let mut c = Chat::default();
        c.ask("hi");
        c.event(&Event::Text("One.".into()));
        c.event(&Event::Tool("mcp__tandem__execute".into()));
        c.event(&Event::Text("Two.".into()));
        assert_eq!(c.rows()[1], ChatRow::Said("One.\n\nTwo.".into()));
    }

    #[test]
    fn failures_are_worded_for_the_human() {
        let mut c = Chat::default();
        c.ask("hi");
        c.event(&done(Some("Invalid API key · Please run /login")));
        assert!(matches!(
            c.rows().last(),
            Some(ChatRow::Problem(p)) if p.contains("isn't signed in")
        ));
        assert!(c.can_ask(), "the human can try again");
        let mut c = Chat::default();
        c.ask("hi");
        c.ended();
        assert_eq!(c.phase(), &Phase::Failed("The agent stopped.".into()));
    }

    #[test]
    fn quotes_are_one_short_line() {
        assert_eq!(
            quote("check the\nbaggage  price"),
            "check the baggage price"
        );
        let long = "word ".repeat(40);
        let q = quote(&long);
        assert!(q.ends_with('…'));
        assert!(q.chars().count() <= QUOTE_CHARS + 1);
        assert!(!q.contains("  "));
    }

    #[test]
    fn copy_is_calm() {
        for s in [PLACEHOLDER, THIS_TAB, NO_CLAUDE, STEPS, CHAT] {
            assert!(!s.contains('!'));
        }
    }
}
