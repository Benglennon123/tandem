//! The agents page: every agent, the tabs each holds, and what each did. See ADR
//! 0050.
//!
//! One [`AgentCenter`] per process collects what the broker reports: agents coming
//! and going, the tabs they hold, their calls, the steps they take and changes of
//! control. It words each step as the agent panel does, with the same secret rules,
//! and returns the [`Write`]s the shell keeps in the profile. Tasks from earlier
//! sessions come back from the profile as plain lines.

mod facts;
mod lines;
mod view;

use std::time::SystemTime;

use tandem_core::agents::{AgentEvent, AgentNews};
use tandem_core::trail::Step;
use tandem_core::{AgentId, Control, TabId};
use tandem_history::{AgentLine, AgentTask};

pub use facts::{Fact, span};
pub use lines::{HistoryKind, HistoryLine};
pub use view::{
    AgentHeader, BodyRow, Dot, HaltButton, ListRow, MAX_SHOWN, SiteRule, TabAction, body_rows,
    list_rows,
};

use super::trail::Entry;

/// The most lines an agent keeps in memory this session. Older ones are dropped and
/// counted. The profile keeps its own cap per task.
pub const MAX_LINES: usize = 2_000;

/// How many earlier tasks the list shows.
pub const MAX_EARLIER: usize = 50;

/// How long the profile keeps a task, in days.
pub const KEEP_DAYS: u64 = 30;

/// Where an agent is in its session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Life {
    /// Connected, and may act.
    Working,
    /// The human paused it.
    Paused,
    /// The human stopped it.
    Stopped,
    /// It disconnected.
    Gone,
}

/// A tab an agent holds now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldTab {
    /// The tab.
    pub tab: TabId,
    /// The agent took it from the human.
    pub taken: bool,
    /// Who controls it.
    pub control: Control,
    /// The agent's latest step in it, worded.
    pub latest: Option<String>,
}

/// One agent connected this session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// Its id in the broker.
    pub id: AgentId,
    /// Its display name.
    pub name: String,
    /// When it connected.
    pub started: SystemTime,
    /// Where it is in its session.
    pub life: Life,
    /// The tabs it holds, in the order it got them.
    pub tabs: Vec<HeldTab>,
    /// What it did, oldest first.
    pub lines: Vec<HistoryLine>,
    /// Lines dropped for [`MAX_LINES`].
    pub dropped: usize,
    /// The run in progress, or 0 between runs.
    pub run: u32,
    /// Runs so far.
    pub runs: u32,
    /// When it last did anything, to pick it when the page opens.
    pub last_active: SystemTime,
    /// What it last said it is doing, in one line.
    pub task: Option<String>,
}

impl Agent {
    fn new(id: AgentId, name: String, now: SystemTime) -> Self {
        Self {
            id,
            name,
            started: now,
            life: Life::Working,
            tabs: Vec::new(),
            lines: Vec::new(),
            dropped: 0,
            run: 0,
            runs: 0,
            last_active: now,
            task: None,
        }
    }

    /// The key its task has in the profile.
    #[must_use]
    pub fn key(&self) -> String {
        self.id.to_string()
    }

    /// True while some tab waits on the human.
    #[must_use]
    pub fn needs_you(&self) -> bool {
        self.tabs.iter().any(|t| waits(&t.control))
    }
}

/// A task from an earlier session, or one this session already ended, as the
/// profile keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierTask {
    /// The task.
    pub task: AgentTask,
    /// Its lines, once read.
    pub lines: Option<Vec<HistoryLine>>,
}

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// An agent from this session.
    Agent(AgentId),
    /// An earlier task, by key.
    Earlier(String),
    /// The human's site rules for every agent.
    Rules,
    /// Connecting agent apps to tandem.
    Connect,
}

/// What the shell keeps in the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    /// A task began.
    Start(AgentTask),
    /// A line of a task.
    Line {
        /// The task's key.
        key: String,
        /// The line.
        line: AgentLine,
    },
    /// A task ended.
    End {
        /// The task's key.
        key: String,
        /// When.
        at: SystemTime,
        /// How, in a word: `gone` or `stopped`.
        ending: &'static str,
    },
}

/// Every agent this session, and earlier tasks from the profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentCenter {
    agents: Vec<Agent>,
    earlier: Vec<EarlierTask>,
    pick: Option<Pick>,
}

impl AgentCenter {
    /// This session's agents, in the order they connected.
    #[must_use]
    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }

    /// One agent.
    #[must_use]
    pub fn agent(&self, id: AgentId) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }

    /// Earlier tasks, newest first.
    #[must_use]
    pub fn earlier(&self) -> &[EarlierTask] {
        &self.earlier
    }

    /// What the page shows, if anything.
    #[must_use]
    pub fn pick(&self) -> Option<&Pick> {
        self.pick.as_ref()
    }

    /// True when the page shows Connect an agent: the human picked it, or there is
    /// nothing else to show yet.
    #[must_use]
    pub fn on_connect(&self) -> bool {
        matches!(self.pick, None | Some(Pick::Connect))
    }

    /// Shows `pick`. An earlier task whose lines are not read yet returns its key, for
    /// the shell to read them.
    pub fn choose(&mut self, pick: Pick) -> Option<String> {
        let unread = match &pick {
            Pick::Earlier(key) => self
                .earlier
                .iter()
                .find(|e| &e.task.key == key && e.lines.is_none())
                .map(|e| e.task.key.clone()),
            Pick::Agent(_) | Pick::Rules | Pick::Connect => None,
        };
        self.pick = Some(pick);
        unread
    }

    /// Picks what the page opens on: the agent that needs the human, else the one
    /// active last, else the newest earlier task. Keeps the pick if it still exists.
    pub fn open(&mut self) -> Option<String> {
        let still = match &self.pick {
            Some(Pick::Agent(id)) => self.agent(*id).is_some(),
            Some(Pick::Earlier(key)) => self.earlier.iter().any(|e| &e.task.key == key),
            Some(Pick::Rules | Pick::Connect) => true,
            None => false,
        };
        let needs = self.agents.iter().find(|a| a.needs_you()).map(|a| a.id);
        let pick = match needs {
            Some(id) => Pick::Agent(id),
            None if still => return None,
            None => match self.agents.iter().max_by_key(|a| a.last_active) {
                Some(a) => Pick::Agent(a.id),
                None => Pick::Earlier(self.earlier.first()?.task.key.clone()),
            },
        };
        self.choose(pick)
    }

    /// Sets the earlier tasks, newest first, leaving out this session's.
    pub fn set_earlier(&mut self, tasks: Vec<AgentTask>) {
        let live: Vec<String> = self.agents.iter().map(Agent::key).collect();
        self.earlier = tasks
            .into_iter()
            .filter(|t| !live.contains(&t.key))
            .take(MAX_EARLIER)
            .map(|task| EarlierTask { task, lines: None })
            .collect();
    }

    /// Sets the lines of an earlier task, as the profile had them.
    pub fn set_earlier_lines(&mut self, key: &str, lines: Vec<AgentLine>) {
        if let Some(e) = self.earlier.iter_mut().find(|e| e.task.key == key) {
            e.lines = Some(lines.iter().map(HistoryLine::from_stored).collect());
        }
    }

    /// Forgets every earlier task, as when the human clears agent history.
    pub fn clear_earlier(&mut self) {
        self.earlier.clear();
        if matches!(self.pick, Some(Pick::Earlier(_))) {
            self.pick = None;
        }
    }

    /// Takes in something the broker reported about an agent.
    pub fn news(&mut self, news: AgentNews, now: SystemTime) -> Vec<Write> {
        let AgentNews { agent: id, event } = news;
        if let AgentEvent::Connected { name } = &event {
            if let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) {
                agent.name.clone_from(name);
                return Vec::new();
            }
            let agent = Agent::new(id, name.clone(), now);
            let start = Write::Start(AgentTask {
                key: agent.key(),
                agent: agent.name.clone(),
                started: now,
                ended: None,
                ending: None,
            });
            self.agents.push(agent);
            return vec![start];
        }
        let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) else {
            return Vec::new();
        };
        agent.last_active = now;
        let name = agent.name.clone();
        let mut out = Vec::new();
        match event {
            AgentEvent::Connected { .. } => {}
            AgentEvent::Holds { tab, taken } => {
                agent.tabs.retain(|t| t.tab != tab);
                agent.tabs.push(HeldTab {
                    tab,
                    taken,
                    control: Control::Agent,
                    latest: None,
                });
                let entry = if taken { Entry::Took } else { Entry::Opened };
                out.extend(push(agent, Some(tab), entry.line(&name).into(), now));
            }
            AgentEvent::LetGo { tab } => {
                let held = agent.tabs.iter().position(|t| t.tab == tab);
                let Some(held) = held.map(|i| agent.tabs.remove(i)) else {
                    return out;
                };
                if agent.life == Life::Working || agent.life == Life::Paused {
                    let text = if held.taken {
                        "gave your tab back"
                    } else {
                        "closed a tab"
                    };
                    let line = HistoryLine::new(HistoryKind::Control, text);
                    out.extend(push(agent, Some(tab), line, now));
                }
            }
            AgentEvent::CallStarted { .. } => {
                agent.runs += 1;
                agent.run = agent.runs;
            }
            AgentEvent::Task { task } => agent.task = Some(task),
            AgentEvent::CallEnded { ok, ms } => {
                if agent.run > 0 {
                    let line = HistoryLine::new(HistoryKind::Run, lines::run_text(ok, ms));
                    out.extend(push(agent, None, line, now));
                    agent.run = 0;
                }
            }
            AgentEvent::Paused => {
                agent.life = Life::Paused;
                let line = HistoryLine::new(HistoryKind::Control, format!("you paused {name}"));
                out.extend(push(agent, None, line, now));
            }
            AgentEvent::Resumed => {
                agent.life = Life::Working;
                let line = HistoryLine::new(HistoryKind::Control, format!("you resumed {name}"));
                out.extend(push(agent, None, line, now));
            }
            AgentEvent::Stopped => {
                agent.life = Life::Stopped;
                agent.run = 0;
                let line = HistoryLine::new(HistoryKind::Control, format!("you stopped {name}"));
                out.extend(push(agent, None, line, now));
                out.push(end(agent, now, "stopped"));
            }
            AgentEvent::Gone => {
                agent.run = 0;
                if agent.life != Life::Stopped {
                    agent.life = Life::Gone;
                    let line = HistoryLine::new(HistoryKind::Control, format!("{name} is done"));
                    out.extend(push(agent, None, line, now));
                    out.push(end(agent, now, "gone"));
                }
            }
        }
        out
    }

    /// What `agent` last said it is doing, with the tabs it holds, whose panels
    /// show it.
    #[must_use]
    pub fn task_of(&self, agent: AgentId) -> Option<(&str, Vec<TabId>)> {
        let agent = self.agents.iter().find(|a| a.id == agent)?;
        let tabs = agent.tabs.iter().map(|t| t.tab).collect();
        Some((agent.task.as_deref()?, tabs))
    }

    /// Takes in a step an agent took in `tab`.
    pub fn step(&mut self, tab: TabId, step: &Step, now: SystemTime) -> Vec<Write> {
        let Some(agent) = self.holder_mut(tab) else {
            return Vec::new();
        };
        agent.last_active = now;
        let line: HistoryLine = Entry::Agent(step.clone()).line(&agent.name).into();
        let again = agent.lines.last().is_some_and(|last| {
            last.tab == Some(tab) && last.kind == HistoryKind::Step && last.text == line.text
        }) && matches!(
            step,
            Step::Read | Step::ReadPart { .. } | Step::Screenshot { .. } | Step::Ran(_)
        );
        if again {
            return Vec::new();
        }
        if line.kind == HistoryKind::Step
            && let Some(held) = agent.tabs.iter_mut().find(|t| t.tab == tab)
        {
            held.latest = Some(line.text.clone());
        }
        push(agent, Some(tab), line, now)
    }

    /// Takes in a change of who controls `tab`.
    pub fn control(&mut self, tab: TabId, control: &Control, now: SystemTime) -> Vec<Write> {
        let Some(agent) = self.holder_mut(tab) else {
            return Vec::new();
        };
        let Some(held) = agent.tabs.iter_mut().find(|t| t.tab == tab) else {
            return Vec::new();
        };
        let entry = Entry::for_control(&held.control, control);
        held.control = control.clone();
        match entry {
            Some(entry) => {
                let line = entry.line(&agent.name).into();
                push(agent, Some(tab), line, now)
            }
            None => Vec::new(),
        }
    }

    /// Every tab waiting on the human: its agent, the tab and why.
    #[must_use]
    pub fn needs_you(&self) -> Vec<(AgentId, TabId, String)> {
        let mut out = Vec::new();
        for agent in &self.agents {
            for held in agent.tabs.iter().filter(|t| waits(&t.control)) {
                let line = super::agents::status_line(&super::AgentTab {
                    control: held.control.clone(),
                    ..super::AgentTab::new(agent.name.as_str(), held.taken)
                });
                out.push((agent.id, held.tab, line));
            }
        }
        out
    }

    fn holder_mut(&mut self, tab: TabId) -> Option<&mut Agent> {
        self.agents
            .iter_mut()
            .find(|a| a.tabs.iter().any(|t| t.tab == tab))
    }
}

/// True for a control that waits on the human.
fn waits(control: &Control) -> bool {
    matches!(
        control,
        Control::AwaitingHuman { .. } | Control::AwaitingApproval { .. }
    )
}

/// Adds a line to the agent's history and returns its write.
fn push(
    agent: &mut Agent,
    tab: Option<TabId>,
    mut line: HistoryLine,
    now: SystemTime,
) -> Vec<Write> {
    line.at = now;
    line.run = agent.run;
    line.tab = tab;
    let write = Write::Line {
        key: agent.key(),
        line: line.to_stored(),
    };
    agent.lines.push(line);
    if agent.lines.len() > MAX_LINES {
        agent.lines.remove(0);
        agent.dropped += 1;
    }
    vec![write]
}

fn end(agent: &Agent, at: SystemTime, ending: &'static str) -> Write {
    Write::End {
        key: agent.key(),
        at,
        ending,
    }
}

#[cfg(test)]
mod tests;
