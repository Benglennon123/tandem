//! Agents as a whole: who is connected, which tabs each holds, and the human's pause
//! and stop. See ADR 0050.
//!
//! The broker refuses every call from a paused or stopped agent, wherever it comes
//! from, so a script already running stops at its next action. Each change goes to
//! the [`AgentHook`], as control changes go to the [`crate::ControlHook`], so the
//! chrome's agents page shows what the broker enforces.

use std::collections::HashMap;
use std::sync::Arc;

use tandem_core::AgentId;
use tandem_core::TabId;
use tandem_core::agents::{AgentEvent, AgentNews};

use crate::{Broker, BrokerError, PageHandle, State};

/// Hears every [`AgentEvent`]. It runs with the broker locked, so it must not call
/// the broker. Post the work elsewhere, as the shell does to the chrome.
pub type AgentHook = Arc<dyn Fn(AgentNews) + Send + Sync>;

/// What the human did to an agent as a whole.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Halt {
    /// It may act.
    #[default]
    None,
    /// Paused until the human resumes it.
    Paused,
    /// Stopped for good.
    Stopped,
}

/// Each agent's halt. An agent with none is left out.
#[derive(Debug, Default)]
pub(crate) struct Halts(HashMap<AgentId, Halt>);

impl Halts {
    pub(crate) fn of(&self, agent: AgentId) -> Halt {
        self.0.get(&agent).copied().unwrap_or_default()
    }

    /// Fails while the agent is paused or stopped.
    pub(crate) fn check(&self, agent: AgentId) -> Result<(), BrokerError> {
        match self.of(agent) {
            Halt::None => Ok(()),
            Halt::Paused => Err(BrokerError::AgentPaused),
            Halt::Stopped => Err(BrokerError::Stopped),
        }
    }
}

/// Tells the hook about `agent`.
pub(crate) fn notify(state: &State, agent: AgentId, event: AgentEvent) {
    if let Some(hook) = &state.on_agent {
        hook(AgentNews { agent, event });
    }
}

/// Registers `page` as `tab`'s, now held by its owner, and tells the hook.
pub(crate) fn hold(state: &mut State, tab: TabId, page: PageHandle) {
    state.pages.insert(tab, page);
    if let Some(entry) = state.tabs.get(&tab) {
        let (owner, taken) = (entry.owner, entry.taken);
        notify(state, owner, AgentEvent::Holds { tab, taken });
    }
}

/// Takes a tab out of the broker, tells the hook its agent let go, and hands back its
/// page for the caller to drop outside the lock.
pub(crate) fn forget(state: &mut State, tab: TabId) -> Option<PageHandle> {
    let entry = state.tabs.remove(&tab)?;
    // The human's from here on, while the page is still being let go of.
    entry.hold.human_took();
    let page = state.pages.remove(&tab);
    if page.is_some() {
        notify(state, entry.owner, AgentEvent::LetGo { tab });
    }
    page
}

/// The longest task, in characters. The panel wraps it, so this only keeps a
/// rambling agent from filling the panel.
const TASK_CHARS: usize = 200;

/// `text` on one line, its runs of whitespace made one space, cut after the last
/// whole word within [`TASK_CHARS`]. `None` when nothing is left.
fn one_line(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let line = words.join(" ");
    if line.chars().count() <= TASK_CHARS {
        return Some(line);
    }
    let cut: String = line.chars().take(TASK_CHARS + 1).collect();
    match cut.rfind(' ') {
        Some(end) => Some(cut[..end].trim_end().to_owned()),
        // One word longer than the limit: cut inside it.
        None => Some(cut.chars().take(TASK_CHARS).collect()),
    }
}

impl Broker {
    /// Sends every [`AgentEvent`] to `hook`. See [`AgentHook`].
    #[must_use]
    pub fn with_agent_hook(self, hook: AgentHook) -> Self {
        self.state().on_agent = Some(hook);
        self
    }

    /// Fails while the human has paused or stopped `agent`.
    ///
    /// # Errors
    /// [`BrokerError::AgentPaused`] or [`BrokerError::Stopped`].
    pub fn admit(&self, agent: AgentId) -> Result<(), BrokerError> {
        self.state().halts.check(agent)
    }

    /// Tells the hook that `agent` connected under `name`, and names it.
    pub fn agent_connected(&self, agent: AgentId, name: impl Into<String>) {
        let name = name.into();
        self.set_agent_name(agent, name.clone());
        let name = self.agent_name(agent);
        notify(&self.state(), agent, AgentEvent::Connected { name });
    }

    /// Tells the hook a call from `agent` began, such as one `execute`.
    pub fn call_started(&self, agent: AgentId, tool: &str) {
        let tool = tool.to_owned();
        notify(&self.state(), agent, AgentEvent::CallStarted { tool });
    }

    /// Tells the hook what `agent` says it is doing, as one short line. A blank
    /// line says nothing.
    pub fn set_task(&self, agent: AgentId, task: &str) {
        if let Some(task) = one_line(task) {
            notify(&self.state(), agent, AgentEvent::Task { task });
        }
    }

    /// Tells the hook the call ended.
    pub fn call_ended(&self, agent: AgentId, ok: bool, ms: u64) {
        notify(&self.state(), agent, AgentEvent::CallEnded { ok, ms });
    }

    /// The human pauses `agent` in every tab. Its calls fail until
    /// [`Broker::resume_agent`]. Its tabs keep their control. Pausing a stopped agent
    /// does nothing.
    pub fn pause_agent(&self, agent: AgentId) {
        let mut state = self.state();
        if state.halts.of(agent) != Halt::None {
            return;
        }
        state.halts.0.insert(agent, Halt::Paused);
        notify(&state, agent, AgentEvent::Paused);
        tracing::info!(%agent, "human paused the agent");
    }

    /// The human lets a paused agent carry on, as it was. Does nothing otherwise.
    pub fn resume_agent(&self, agent: AgentId) {
        let mut state = self.state();
        if state.halts.of(agent) != Halt::Paused {
            return;
        }
        state.halts.0.remove(&agent);
        notify(&state, agent, AgentEvent::Resumed);
        tracing::info!(%agent, "human resumed the agent");
    }

    /// The human stops `agent`. It lets go of every tab, as when it disconnects, and
    /// every later call fails with [`BrokerError::Stopped`]. See ADR 0040 and 0050.
    pub fn stop_agent(&self, agent: AgentId) {
        {
            let mut state = self.state();
            if state.halts.of(agent) == Halt::Stopped {
                return;
            }
            state.halts.0.insert(agent, Halt::Stopped);
            notify(&state, agent, AgentEvent::Stopped);
        }
        tracing::info!(%agent, "human stopped the agent");
        self.let_go_of_all(agent);
    }

    /// Tells the hook `agent` disconnected. It forgets the agent's halt, as the id is
    /// never used again.
    pub(crate) fn agent_left(&self, agent: AgentId) {
        let mut state = self.state();
        state.halts.0.remove(&agent);
        notify(&state, agent, AgentEvent::Gone);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tandem_core::Action;

    use super::*;
    use crate::test_engine::Recorder;

    type Heard = Arc<Mutex<Vec<AgentEvent>>>;

    fn broker() -> (Broker, Heard) {
        let heard: Heard = Arc::default();
        let sink = Arc::clone(&heard);
        let broker = Broker::new()
            .with_backend(Arc::new(Recorder::default()))
            .with_agent_hook(Arc::new(move |news| {
                sink.lock().unwrap().push(news.event);
            }));
        (broker, heard)
    }

    #[tokio::test]
    async fn a_paused_agent_is_refused_until_it_resumes() {
        let (b, heard) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.pause_agent(agent);
        b.pause_agent(agent);
        assert!(matches!(
            b.act(agent, tab, Action::Reload).await,
            Err(BrokerError::AgentPaused)
        ));
        assert!(matches!(
            b.open_tab(agent).await,
            Err(BrokerError::AgentPaused)
        ));
        // Another agent carries on.
        let other = AgentId::new();
        b.open_tab(other).await.unwrap();
        b.resume_agent(agent);
        b.act(agent, tab, Action::Reload).await.unwrap();
        let heard = heard.lock().unwrap().clone();
        assert_eq!(
            heard.iter().filter(|e| **e == AgentEvent::Paused).count(),
            1
        );
        assert!(heard.contains(&AgentEvent::Resumed));
    }

    #[tokio::test]
    async fn a_stopped_agent_lets_go_and_stays_stopped() {
        let (b, heard) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.stop_agent(agent);
        assert!(b.tabs(agent).is_empty());
        assert!(matches!(b.open_tab(agent).await, Err(BrokerError::Stopped)));
        assert!(matches!(b.admit(agent), Err(BrokerError::Stopped)));
        b.resume_agent(agent);
        b.pause_agent(agent);
        assert!(matches!(b.admit(agent), Err(BrokerError::Stopped)));
        let heard = heard.lock().unwrap().clone();
        assert_eq!(
            heard,
            [
                AgentEvent::Holds { tab, taken: false },
                AgentEvent::Stopped,
                AgentEvent::LetGo { tab },
            ]
        );
    }

    #[tokio::test]
    async fn the_hook_hears_connects_calls_and_goodbyes() {
        let (b, heard) = broker();
        let agent = AgentId::new();
        b.agent_connected(agent, "claude");
        b.call_started(agent, "execute");
        b.set_task(agent, "  Booking a table\n for two ");
        b.set_task(agent, " \n ");
        b.call_ended(agent, true, 12);
        b.pause_agent(agent);
        b.agent_gone(agent);
        // A new connection never reuses the id, so its halt is forgotten.
        assert!(b.admit(agent).is_ok());
        assert_eq!(
            heard.lock().unwrap().clone(),
            [
                AgentEvent::Connected {
                    name: "claude".into()
                },
                AgentEvent::CallStarted {
                    tool: "execute".into()
                },
                AgentEvent::Task {
                    task: "Booking a table for two".into()
                },
                AgentEvent::CallEnded { ok: true, ms: 12 },
                AgentEvent::Paused,
                AgentEvent::Gone,
            ]
        );
    }

    #[test]
    fn a_long_task_is_cut_to_one_line() {
        let long = "word\n".repeat(60);
        let line = one_line(&long).unwrap();
        assert!(line.chars().count() <= TASK_CHARS);
        assert!(line.ends_with("word"));
        assert!(!line.contains('\n'));
    }
}
