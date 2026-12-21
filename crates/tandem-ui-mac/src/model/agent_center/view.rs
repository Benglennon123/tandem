//! What the agents page draws: the list on the left, and the rows of the picked
//! agent or task on the right. Plain rows, in order, for the AppKit layer to stack.

use std::time::SystemTime;

use tandem_core::{AgentId, Control, TabId};

use super::facts::{Fact, facts};
use super::lines::{HistoryKind, HistoryLine};
use super::{Agent, AgentCenter, EarlierTask, Life, Pick};
use crate::model::AgentTab;
use crate::model::agent_mark::title_for;
use crate::model::agents::GroupState;

/// The most history lines the page draws. Older ones are counted.
pub const MAX_SHOWN: usize = 400;

/// The dot beside an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    /// It works: the accent, breathing.
    Working,
    /// A tab waits on the human: `needs-you`, still.
    NeedsYou,
    /// The human paused it: `ink-3`, still.
    Paused,
    /// No dot.
    None,
}

/// One row of the list on the left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListRow {
    /// The human's site rules, first in the list.
    Rules {
        /// The page shows them.
        picked: bool,
    },
    /// Connecting agent apps, second in the list.
    Connect {
        /// The page shows it.
        picked: bool,
    },
    /// A section's name: "Needs you", "Agents" or "Earlier".
    Heading(&'static str),
    /// A tab waiting on the human. Pressing it goes to the tab.
    NeedsYou {
        /// Its agent.
        agent: AgentId,
        /// The tab.
        tab: TabId,
        /// The agent's name and why, in mono.
        text: String,
    },
    /// An agent from this session.
    Agent {
        /// Its id.
        id: AgentId,
        /// Its name, for its mark.
        name: String,
        /// How the page names it, such as "Claude".
        title: String,
        /// What it is doing, in mono, such as "working".
        status: String,
        /// Its dot.
        dot: Dot,
        /// The page shows it.
        picked: bool,
    },
    /// An earlier task.
    Earlier {
        /// Its key.
        key: String,
        /// The agent's name, for its mark.
        name: String,
        /// How the page names it.
        title: String,
        /// When it began. The AppKit layer words it.
        started: SystemTime,
        /// The page shows it.
        picked: bool,
    },
}

/// The list on the left: the site rules, connecting an agent, what needs the human,
/// this session's agents, earlier tasks.
#[must_use]
pub fn list_rows(center: &AgentCenter) -> Vec<ListRow> {
    let picked = center.pick();
    let mut rows = vec![
        ListRow::Rules {
            picked: picked == Some(&Pick::Rules),
        },
        ListRow::Connect {
            picked: center.on_connect(),
        },
    ];
    let needs = center.needs_you();
    if !needs.is_empty() {
        rows.push(ListRow::Heading("Needs you"));
        rows.extend(
            needs
                .into_iter()
                .map(|(agent, tab, text)| ListRow::NeedsYou { agent, tab, text }),
        );
    }
    if !center.agents().is_empty() {
        rows.push(ListRow::Heading("Agents"));
        // Connected agents first, each group in the order they came.
        let (live, gone): (Vec<&Agent>, Vec<&Agent>) = center
            .agents()
            .iter()
            .partition(|a| matches!(a.life, Life::Working | Life::Paused));
        rows.extend(live.into_iter().chain(gone).map(|a| ListRow::Agent {
            id: a.id,
            name: a.name.clone(),
            title: title_for(&a.name),
            status: state(a).to_owned(),
            dot: dot(a),
            picked: picked == Some(&Pick::Agent(a.id)),
        }));
    }
    if !center.earlier().is_empty() {
        rows.push(ListRow::Heading("Earlier"));
        rows.extend(center.earlier().iter().map(|e| ListRow::Earlier {
            key: e.task.key.clone(),
            name: e.task.agent.clone(),
            title: title_for(&e.task.agent),
            started: e.task.started,
            picked: picked == Some(&Pick::Earlier(e.task.key.clone())),
        }));
    }
    rows
}

/// The pause button's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HaltButton {
    /// "Pause".
    Pause,
    /// "Resume".
    Resume,
}

/// The head of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentHeader {
    /// The agent's name, for its mark.
    pub name: String,
    /// How the page names it, such as "Claude".
    pub title: String,
    /// Its figures: tabs, steps, runs and time.
    pub facts: Vec<Fact>,
    /// Its status line, in mono, such as "claude · working".
    pub status: String,
    /// Its dot.
    pub dot: Dot,
    /// Pause or Resume, while it is connected.
    pub halt: Option<HaltButton>,
    /// Stop shows, while it is connected.
    pub stop: bool,
    /// The agent, for its buttons. `None` for an earlier task.
    pub agent: Option<AgentId>,
}

/// What a tab row's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    /// The human takes the tab.
    TakeOver,
    /// The human hands it back to the agent.
    HandBack,
}

/// A rule an agent follows on a site, from per-site rules. None exist yet: this is
/// the slot they fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteRule {
    /// The site.
    pub site: String,
    /// The rule, in a short line.
    pub text: String,
}

/// One row of the page body, top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyRow {
    /// A section's name: "Now", "Site rules" or "History".
    Section(&'static str),
    /// A quiet line in `ink-3`, such as "No tabs".
    Note(&'static str),
    /// A tab the agent holds.
    Tab {
        /// The tab. The AppKit layer reads its title and host.
        tab: TabId,
        /// Its state in the sidebar's words, such as "working" or the agent's reason.
        state: String,
        /// The tab waits on the human.
        waiting: bool,
        /// The agent's latest step in it.
        latest: Option<String>,
        /// The agent works in it now, so `latest` is in the accent.
        working: bool,
        /// Its button besides Go to.
        action: Option<TabAction>,
    },
    /// A rule from per-site rules.
    Rule(SiteRule),
    /// A task: one connection.
    Task {
        /// When it began.
        started: SystemTime,
        /// Steps in it.
        steps: usize,
    },
    /// "12 earlier lines".
    Earlier(usize),
    /// A run's heading.
    Run {
        /// Its number, from 1.
        number: u32,
        /// How it went, such as "6 s", "threw after 2 s" or "running".
        how: String,
        /// It is running now.
        live: bool,
    },
    /// One line.
    Line {
        /// When it happened.
        at: SystemTime,
        /// What it says.
        text: String,
        /// How it shows.
        kind: HistoryKind,
        /// It sits under a run.
        indent: bool,
        /// The agent's latest step while it works, in the accent.
        latest: bool,
        /// The tab to go to when pressed, while it is open.
        tab: Option<TabId>,
    },
}

/// The head and rows for the picked agent or task. `rules` is what per-site rules
/// say for this agent, empty until they exist. `now` times a live agent.
#[must_use]
pub fn body_rows(
    center: &AgentCenter,
    rules: &[SiteRule],
    now: SystemTime,
) -> Option<(AgentHeader, Vec<BodyRow>)> {
    match center.pick()? {
        Pick::Agent(id) => center.agent(*id).map(|a| agent_body(a, rules, now)),
        Pick::Earlier(key) => center
            .earlier()
            .iter()
            .find(|e| &e.task.key == key)
            .map(earlier_body),
        Pick::Rules | Pick::Connect => None,
    }
}

fn agent_body(agent: &Agent, rules: &[SiteRule], now: SystemTime) -> (AgentHeader, Vec<BodyRow>) {
    let connected = matches!(agent.life, Life::Working | Life::Paused);
    let until = if connected { now } else { agent.last_active };
    let header = AgentHeader {
        name: agent.name.clone(),
        title: title_for(&agent.name),
        facts: facts(
            connected.then_some(agent.tabs.len()),
            &agent.lines,
            agent.started,
            until,
        ),
        status: format!("{} · {}", agent.name, state(agent)),
        dot: dot(agent),
        halt: match agent.life {
            Life::Working => Some(HaltButton::Pause),
            Life::Paused => Some(HaltButton::Resume),
            Life::Stopped | Life::Gone => None,
        },
        stop: connected,
        agent: Some(agent.id),
    };
    let mut rows = vec![BodyRow::Section("Now")];
    if agent.tabs.is_empty() {
        rows.push(BodyRow::Note(if connected {
            "No tabs"
        } else {
            "Holds no tabs"
        }));
    }
    for held in &agent.tabs {
        let tab = AgentTab {
            control: held.control.clone(),
            ..AgentTab::new(agent.name.as_str(), held.taken)
        };
        let action = tab.pill_next().map(|next| match next {
            Control::Agent => TabAction::HandBack,
            _ => TabAction::TakeOver,
        });
        rows.push(BodyRow::Tab {
            tab: held.tab,
            state: tab_state(&held.control),
            waiting: super::waits(&held.control),
            latest: held.latest.clone(),
            working: agent.life == Life::Working && held.control == Control::Agent,
            action,
        });
    }
    rows.push(BodyRow::Section("Site rules"));
    if rules.is_empty() {
        rows.push(BodyRow::Note(
            "No site rules yet. Rules you set for its sites show here.",
        ));
    }
    rows.extend(rules.iter().cloned().map(BodyRow::Rule));
    rows.push(BodyRow::Section("History"));
    rows.push(BodyRow::Task {
        started: agent.started,
        steps: steps(&agent.lines),
    });
    let working = agent.life == Life::Working && agent.run > 0;
    history(
        &mut rows,
        &agent.lines,
        agent.dropped,
        working.then_some(agent.run),
    );
    (header, rows)
}

fn earlier_body(e: &EarlierTask) -> (AgentHeader, Vec<BodyRow>) {
    let ending = match e.task.ending.as_deref() {
        Some("stopped") => "you stopped it",
        Some(_) => "done",
        None => "ended when tandem quit",
    };
    let header = AgentHeader {
        name: e.task.agent.clone(),
        title: title_for(&e.task.agent),
        facts: facts(
            None,
            e.lines.as_deref().unwrap_or_default(),
            e.task.started,
            e.task.ended.unwrap_or(e.task.started),
        ),
        status: format!("{} · {ending}", e.task.agent),
        dot: Dot::None,
        halt: None,
        stop: false,
        agent: None,
    };
    let mut rows = vec![BodyRow::Section("History")];
    match &e.lines {
        Some(lines) => {
            rows.push(BodyRow::Task {
                started: e.task.started,
                steps: steps(lines),
            });
            history(&mut rows, lines, 0, None);
        }
        None => rows.push(BodyRow::Note("Reading")),
    }
    (header, rows)
}

/// Adds a task's lines, grouped by run. `live` is the run in progress.
fn history(rows: &mut Vec<BodyRow>, lines: &[HistoryLine], dropped: usize, live: Option<u32>) {
    let skip = lines.len().saturating_sub(MAX_SHOWN);
    if dropped + skip > 0 {
        rows.push(BodyRow::Earlier(dropped + skip));
    }
    let shown = &lines[skip..];
    let latest = live.and_then(|run| {
        shown
            .iter()
            .rposition(|l| l.run == run && l.kind == HistoryKind::Step)
    });
    let mut run = 0;
    for (i, line) in shown.iter().enumerate() {
        if line.kind == HistoryKind::Run {
            continue;
        }
        if line.run != run && line.run > 0 {
            let end = shown[i..]
                .iter()
                .take_while(|l| l.run == line.run)
                .find(|l| l.kind == HistoryKind::Run);
            let running = end.is_none() && live == Some(line.run);
            let how = match end {
                Some(end) => end.text.clone(),
                None if running => "running".to_owned(),
                None => "ended".to_owned(),
            };
            rows.push(BodyRow::Run {
                number: line.run,
                how,
                live: running,
            });
        }
        run = line.run;
        rows.push(BodyRow::Line {
            at: line.at,
            text: line.text.clone(),
            kind: line.kind,
            indent: line.run > 0,
            latest: latest == Some(i),
            tab: line.tab,
        });
    }
}

fn steps(lines: &[HistoryLine]) -> usize {
    lines.iter().filter(|l| l.kind == HistoryKind::Step).count()
}

fn dot(agent: &Agent) -> Dot {
    match agent.life {
        Life::Stopped | Life::Gone => Dot::None,
        _ if agent.needs_you() => Dot::NeedsYou,
        Life::Paused => Dot::Paused,
        Life::Working if agent.tabs.iter().any(|t| t.control == Control::Agent) => Dot::Working,
        Life::Working => Dot::None,
    }
}

fn state(agent: &Agent) -> &'static str {
    match agent.life {
        Life::Paused => "paused",
        Life::Stopped => "stopped",
        Life::Gone => "done",
        Life::Working if agent.tabs.is_empty() => "connected",
        Life::Working => GroupState::of(agent.tabs.iter().map(|t| &t.control)).label(),
    }
}

fn tab_state(control: &Control) -> String {
    match control {
        Control::AwaitingHuman { reason } if !reason.trim().is_empty() => reason.trim().to_owned(),
        Control::AwaitingApproval { ask } => ask.status(),
        Control::Kept => crate::model::agents::KEPT.to_owned(),
        control => GroupState::of([control]).label().to_owned(),
    }
}
