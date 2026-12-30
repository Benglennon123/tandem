//! A scripted engine for the MCP tests.
//!
//! It loads nothing. Each test says what a snapshot returns. Pages record the actions
//! they get and answer with the last URL they were sent to. The tests check the MCP
//! layer's arguments and results, never page behaviour. A page that is dropped stays
//! open as a tab its agent left, as in the shell.

#![allow(dead_code, unreachable_pub, clippy::unwrap_used)] // Each test binary uses a part.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tandem_broker::Broker;
use tandem_core::{
    Action, ActionResult, Evaluate, HumanTab, PointMap, Screenshot, ScreenshotOptions, Snapshot,
    SnapshotNode, SnapshotOptions, TabId,
};
use tandem_engine::{EngineBackend, EngineError, OpenPage, Page};
use url::Url;

/// Every action the pages of one [`Scripted`] got, in order.
pub type Actions = Arc<Mutex<Vec<Action>>>;

/// An engine whose pages return one given snapshot.
pub struct Scripted {
    snapshot: Snapshot,
    actions: Actions,
    free: Arc<Mutex<Vec<HumanTab>>>,
}

impl Scripted {
    /// Pages return `snapshot`.
    pub fn new(snapshot: Snapshot) -> Self {
        Self {
            snapshot,
            actions: Arc::default(),
            free: Arc::default(),
        }
    }

    fn page(&self, tab: TabId) -> Box<dyn Page> {
        Box::new(ScriptedPage {
            tab,
            free: Arc::clone(&self.free),
            snapshot: self.snapshot.clone(),
            actions: Arc::clone(&self.actions),
            url: None,
        })
    }

    /// The actions every page got.
    pub fn actions(&self) -> Actions {
        Arc::clone(&self.actions)
    }
}

/// A sign-in form: a heading, an email field and a button.
pub fn sign_in() -> Snapshot {
    let node = |r: &str, role: &str, name: &str| SnapshotNode {
        node_ref: Some(r.into()),
        role: role.to_owned(),
        name: name.to_owned(),
        ..SnapshotNode::default()
    };
    Snapshot {
        text: "- heading \"Sign in\" [ref=e1]\n- textbox \"Email\" [ref=e2]\n- button \"Continue\" [ref=e3]\n"
            .to_owned(),
        nodes: vec![
            node("e1", "heading", "Sign in"),
            node("e2", "textbox", "Email"),
            node("e3", "button", "Continue"),
        ],
        truncated: false,
    }
}

/// A broker with one scripted engine behind it, and the actions its pages get.
pub fn broker(snapshot: Snapshot) -> (Arc<Broker>, Actions) {
    with_approvals(snapshot, true)
}

/// The same, with approvals on or off, for tests of the plumbing alone.
#[allow(dead_code)]
pub fn with_approvals(snapshot: Snapshot, on: bool) -> (Arc<Broker>, Actions) {
    let engine = Scripted::new(snapshot);
    let actions = engine.actions();
    let broker = Broker::new()
        .with_backend(Arc::new(engine))
        .with_approvals(on);
    (Arc::new(broker), actions)
}

#[async_trait]
impl EngineBackend for Scripted {
    async fn open_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        Ok(self.page(request.tab))
    }

    async fn human_tabs(&self) -> Vec<HumanTab> {
        self.free.lock().unwrap().clone()
    }

    async fn take_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        let mut free = self.free.lock().unwrap();
        let at = free.iter().position(|t| t.id == request.tab);
        let at = at.ok_or_else(|| EngineError::Refused("no such tab".to_owned()))?;
        free.remove(at);
        Ok(self.page(request.tab))
    }

    fn close_page(&self, _tab: TabId) -> Result<(), EngineError> {
        Ok(())
    }
}

struct ScriptedPage {
    tab: TabId,
    free: Arc<Mutex<Vec<HumanTab>>>,
    snapshot: Snapshot,
    actions: Actions,
    url: Option<Url>,
}

impl Drop for ScriptedPage {
    fn drop(&mut self) {
        self.free.lock().unwrap().push(HumanTab {
            id: self.tab,
            url: self.url.as_ref().map(Url::to_string).unwrap_or_default(),
            title: "Page".to_owned(),
            active: false,
            left: true,
        });
    }
}

#[async_trait]
impl Page for ScriptedPage {
    async fn act(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        if let Action::Navigate { url } = &action {
            self.url = Some(url.clone());
        }
        self.actions.lock().unwrap().push(action);
        Ok(ActionResult::at(self.url.clone(), "Page"))
    }

    async fn snapshot(&mut self, _options: SnapshotOptions) -> Result<Snapshot, EngineError> {
        Ok(self.snapshot.clone())
    }

    async fn screenshot(&mut self, _options: ScreenshotOptions) -> Result<Screenshot, EngineError> {
        Ok(Screenshot {
            mime: "image/jpeg".to_owned(),
            bytes: vec![0xff, 0xd8],
            width: 1,
            height: 1,
            map: PointMap {
                left: 0.0,
                top: 0.0,
                css_per_px: 1.0,
            },
            cut: None,
        })
    }

    async fn evaluate(&mut self, script: Evaluate) -> Result<serde_json::Value, EngineError> {
        Ok(serde_json::json!({ "ran": script.expression() }))
    }

    async fn preview_tailor(
        &mut self,
        tailor: Option<tandem_core::ActiveTailor>,
    ) -> Result<Vec<String>, EngineError> {
        Ok(tailor
            .and_then(|t| t.js)
            .filter(|js| js.contains("throw"))
            .map(|_| vec!["preview: Error: thrown".to_owned()])
            .unwrap_or_default())
    }

    async fn clear_secrets(&mut self) -> Result<(), EngineError> {
        Ok(())
    }

    /// Echoes the query back, so a test sees what reached the engine.
    async fn dev_log(
        &mut self,
        query: tandem_core::DevLogQuery,
    ) -> Result<tandem_core::DevLog, EngineError> {
        Ok(tandem_core::DevLog {
            console: vec![format!("{query:?}")],
            network: vec!["404 GET /api/user (fetch, 12 ms)".to_owned()],
            note: None,
        })
    }
}
