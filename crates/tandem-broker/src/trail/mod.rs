//! The trail: each step an agent took in a tab, handed to the chrome as it happens.
//!
//! The broker remembers the role and name of every ref it passed to the agent, so a
//! step can say "clicked History" rather than "clicked e12". It keeps no steps
//! itself. Each one goes to the [`TrailHook`], as control changes go to the
//! [`crate::ControlHook`]. Only actions that worked make a step. Typed text only
//! shows for a field the agent saw that holds no secret. See ADR 0033.

mod refs;
pub(crate) mod script;
mod step;

use std::sync::Arc;

use tandem_core::trail::Step;
use tandem_core::{Action, ActionResult, NodeRef, Snapshot, TabId};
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
        let entry = state.tabs.get(&tab)?;
        // A click at a point names what the guard found there.
        if let (Action::ClickAt { x, y, .. }, Some((at, target))) = (action, &entry.point)
            && *at == (*x, *y)
        {
            return Some(Step::Clicked {
                target: Some(target.clone()),
            });
        }
        Some(step::step_for(action, &entry.refs))
    }

    /// The step a look at the page takes: the whole page, part of it by `root`, or
    /// a search for `query`. A screenshot when `shot`, of the whole page when `full`.
    pub(crate) fn look_step(&self, tab: TabId, look: Look<'_>) -> Step {
        let state = self.state();
        let part = look.root.and_then(|r| {
            let entry = state.tabs.get(&tab)?;
            entry.refs.get(r).map(|k| k.target.clone())
        });
        match look {
            Look {
                shot: true, full, ..
            } => Step::Screenshot {
                part,
                full_page: full && look.root.is_none(),
            },
            Look {
                root: None,
                query: None,
                ..
            } => Step::Read,
            Look { query, .. } => Step::ReadPart {
                part,
                query: query.map(str::to_owned),
            },
        }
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

/// A look at the page, for [`Broker::look_step`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Look<'a> {
    /// The node it looked within.
    pub(crate) root: Option<&'a NodeRef>,
    /// Text it looked for.
    pub(crate) query: Option<&'a str>,
    /// A screenshot rather than a snapshot.
    pub(crate) shot: bool,
    /// A screenshot of the whole page.
    pub(crate) full: bool,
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
    async fn looks_and_scripts_say_what_they_did() {
        let engine = Recorder::default();
        engine.set_snapshot(Snapshot {
            nodes: vec![field("e1", "list", "Results")],
            ..Snapshot::default()
        });
        let (b, steps) = broker(engine);
        let b = b.with_approvals(false);
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.snapshot(agent, tab, SnapshotOptions::default())
            .await
            .unwrap();
        let within = SnapshotOptions {
            root: Some(NodeRef::from("e1")),
            query: Some("price".into()),
            ..SnapshotOptions::default()
        };
        b.snapshot(agent, tab, within).await.unwrap();
        let script = tandem_core::Evaluate::new(
            tandem_core::Script::Expression("document.title".into()),
            vec![],
        )
        .unwrap();
        b.evaluate(agent, tab, script).await.unwrap();

        let steps = steps.lock().unwrap().clone();
        assert_eq!(steps[0], Step::Read);
        assert_eq!(
            steps[1],
            Step::ReadPart {
                part: Some(Target::new("list", "Results")),
                query: Some("price".into()),
            }
        );
        // The recording engine answers with the text it ran, and reports nothing.
        let Step::Ran(did) = &steps[2] else {
            panic!("{:?}", steps[2]);
        };
        assert!(matches!(
            did.answer,
            tandem_core::trail::Answer::Text { .. }
        ));
        assert!(did.clicked.is_empty() && did.went.is_none());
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
