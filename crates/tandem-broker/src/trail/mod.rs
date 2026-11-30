//! The trail: each step an agent took in a tab, handed to the chrome as it happens.
//!
//! The broker remembers the role and name of every ref it passed to the agent, so a
//! step can say "clicked History" rather than "clicked e12". It keeps no steps
//! itself. Each one goes to the [`TrailHook`], as control changes go to the
//! [`crate::ControlHook`]. Only actions that worked make a step. Typed text only
//! shows for a field the agent saw that holds no secret. See ADR 0033.

mod refs;
mod step;

use std::sync::Arc;

use tandem_core::trail::Step;
use tandem_core::{Action, ActionResult, Snapshot, TabId};
use url::Url;

pub(crate) use refs::Refs;

use crate::{Broker, State, lock_state};

/// Hears each step an agent takes in a tab. It runs with the broker locked, so it
/// must not call the broker. Post the work elsewhere, as the shell does to the chrome.
pub type TrailHook = Arc<dyn Fn(TabId, Step) + Send + Sync>;

impl Broker {
    /// Sends each step an agent takes to `hook`. See [`TrailHook`].
    #[must_use]
    pub fn with_trail_hook(self, hook: TrailHook) -> Self {
        lock_state(&self.state).on_trail = Some(hook);
        self
    }

    /// The step `action` takes on `tab`, named from what the agent has seen there.
    /// Call before the action runs, while its refs still mean what the agent saw.
    pub(crate) fn trail_step(&self, tab: TabId, action: &Action) -> Option<Step> {
        let state = self.state();
        state
            .tabs
            .get(&tab)
            .map(|entry| step::step_for(action, &entry.refs))
    }

    /// An action worked: hands its step to the hook, then the page it landed on if
    /// that is new, and learns the refs its result names.
    pub(crate) fn trail_acted(&self, tab: TabId, step: Option<Step>, result: &ActionResult) {
        let mut state = self.state();
        let landed = learn(
            &mut state,
            tab,
            result.snapshot.as_ref(),
            result.url.as_ref(),
        );
        let Some(hook) = &state.on_trail else { return };
        if let Some(step) = step {
            hook(tab, step);
        }
        if let Some(place) = landed {
            hook(
                tab,
                Step::Landed {
                    title: result.title.trim().to_owned(),
                    place,
                },
            );
        }
    }

    /// The agent read, or looked at, the page. Learns the refs a snapshot names.
    pub(crate) fn trail_read(&self, tab: TabId, step: Step, snapshot: Option<&Snapshot>) {
        let mut state = self.state();
        learn(&mut state, tab, snapshot, None);
        if let Some(hook) = &state.on_trail {
            hook(tab, step);
        }
    }
}

/// Learns refs from `snapshot` and notes the page at `url`. Returns where the tab
/// landed when `url` is a new page, fragments aside.
fn learn(
    state: &mut State,
    tab: TabId,
    snapshot: Option<&Snapshot>,
    url: Option<&Url>,
) -> Option<String> {
    let entry = state.tabs.get_mut(&tab)?;
    if let Some(snapshot) = snapshot {
        entry.refs.learn(&snapshot.nodes);
    }
    let mut page = url?.clone();
    page.set_fragment(None);
    if entry.trail_page.as_ref() == Some(&page) {
        return None;
    }
    let place = step::place(&page);
    entry.trail_page = Some(page);
    Some(place)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tandem_core::trail::Target;
    use tandem_core::{AgentId, NodeRef, SnapshotNode, SnapshotOptions};

    use super::*;
    use crate::test_engine::Recorder;

    type Steps = Arc<Mutex<Vec<Step>>>;

    fn broker(engine: Recorder) -> (Broker, Steps) {
        let steps = Steps::default();
        let hook: TrailHook = Arc::new({
            let steps = Arc::clone(&steps);
            move |_, step| steps.lock().unwrap().push(step)
        });
        let b = Broker::new()
            .with_backend(Arc::new(engine))
            .with_trail_hook(hook);
        (b, steps)
    }

    fn field(r: &str, role: &str, name: &str) -> SnapshotNode {
        SnapshotNode {
            node_ref: Some(NodeRef::from(r)),
            role: role.into(),
            name: name.into(),
            states: Vec::new(),
            value: None,
            url: None,
            options: Vec::new(),
            children: Vec::new(),
        }
    }

    fn act(json: serde_json::Value) -> Action {
        serde_json::from_value(json).unwrap()
    }

    #[tokio::test]
    async fn steps_name_what_the_agent_saw_and_hide_secrets() {
        let engine = Recorder::default();
        engine.set_snapshot(Snapshot {
            nodes: vec![
                field("e1", "searchbox", "Search"),
                field("e2", "textbox", "Password"),
            ],
            ..Snapshot::default()
        });
        let (b, steps) = broker(engine);
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let url = Url::parse("https://en.wikipedia.org/wiki/Main_Page#top").unwrap();
        b.act(agent, tab, Action::Navigate { url }).await.unwrap();
        b.snapshot(agent, tab, SnapshotOptions::default())
            .await
            .unwrap();
        let typed = |r: &str| act(serde_json::json!({"kind":"type","ref":r,"text":"hunter2"}));
        b.act(agent, tab, typed("e1")).await.unwrap();
        b.act(agent, tab, typed("e2")).await.unwrap();

        let steps = steps.lock().unwrap().clone();
        assert_eq!(
            steps,
            [
                Step::Went {
                    to: "en.wikipedia.org/wiki/Main_Page".into()
                },
                Step::Landed {
                    title: String::new(),
                    place: "en.wikipedia.org/wiki/Main_Page".into()
                },
                Step::Read,
                Step::Typed {
                    into: Some(Target::new("searchbox", "Search")),
                    text: Some("hunter2".into()),
                    submitted: false
                },
                Step::Typed {
                    into: Some(Target::new("textbox", "Password")),
                    text: None,
                    submitted: false
                },
            ]
        );
    }

    #[tokio::test]
    async fn refused_actions_make_no_step() {
        let (b, steps) = broker(Recorder::default());
        let (owner, other) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(owner).await.unwrap();
        let click = act(serde_json::json!({"kind":"click","ref":"e1"}));
        assert!(b.act(other, tab, click.clone()).await.is_err());
        assert!(steps.lock().unwrap().is_empty());
        b.act(owner, tab, click).await.unwrap();
        assert_eq!(*steps.lock().unwrap(), [Step::Clicked { target: None }]);
    }
}
