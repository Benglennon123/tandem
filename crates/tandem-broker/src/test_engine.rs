//! A recording engine for the broker's own tests.
//!
//! It loads nothing and pretends nothing: each page writes down what it was asked,
//! as text, and answers with the last URL it was sent to and an empty snapshot. The
//! tests check the broker's rules, never page behaviour.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use serde_json::Value;
use tandem_core::{
    Action, ActionResult, Evaluate, HumanTab, PointMap, Screenshot, ScreenshotOptions, Snapshot,
    SnapshotOptions,
};
use tandem_engine::{
    Attention, DownloadNews, EngineBackend, EngineError, NewPage, OpenPage, Page, PageOwner,
    PageReport,
};
use url::Url;

/// What every page of one [`Recorder`] was asked, in order.
pub(crate) type Calls = Arc<Mutex<Vec<String>>>;

/// Records calls instead of loading pages.
#[derive(Default, Clone)]
pub(crate) struct Recorder {
    calls: Calls,
    prompt_on_open: Option<Attention>,
    owners: Arc<Mutex<Vec<PageOwner>>>,
    human: Arc<Mutex<Vec<HumanTab>>>,
    snapshot: Arc<Mutex<Snapshot>>,
    fail_clears: Arc<AtomicBool>,
    passwords: Arc<AtomicBool>,
}

impl Recorder {
    /// Whether every page fails to clear its password fields from now on.
    pub(crate) fn fail_clears(&self, fail: bool) {
        self.fail_clears.store(fail, Ordering::Relaxed);
    }

    /// Whether every page has a filled password field from now on.
    pub(crate) fn passwords(&self, filled: bool) {
        self.passwords.store(filled, Ordering::Relaxed);
    }

    /// Pages report [`Attention::Needed`] with this reason as soon as they open.
    pub(crate) fn prompt_on_open(reason: &str) -> Self {
        Self {
            prompt_on_open: Some(Attention::Needed {
                reason: reason.to_owned(),
            }),
            ..Self::default()
        }
    }

    /// Pages report [`Attention::Asked`] with this note as soon as they open.
    pub(crate) fn ask_on_open(note: &str) -> Self {
        Self {
            prompt_on_open: Some(Attention::Asked {
                note: note.to_owned(),
            }),
            ..Self::default()
        }
    }

    /// Every page's snapshot answers with `snapshot` from now on.
    pub(crate) fn set_snapshot(&self, snapshot: Snapshot) {
        *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = snapshot;
    }

    /// Entries look like `open claude-code`, `navigate https://a.test/`, `click e7`
    /// and `snapshot`.
    pub(crate) fn calls(&self) -> Calls {
        Arc::clone(&self.calls)
    }

    /// The owner of the `i`th page opened, popups included.
    pub(crate) fn owner(&self, i: usize) -> PageOwner {
        self.owners.lock().unwrap_or_else(PoisonError::into_inner)[i].clone()
    }

    /// The `i`th page opens a popup going to `url`.
    pub(crate) fn open_popup(&self, i: usize, url: Option<Url>) {
        let me = self.clone();
        let page: NewPage = Box::new(move |owner| me.page(owner));
        (self.owner(i).report)(PageReport::Opened { url, page });
    }

    /// The `i`th page closes itself.
    pub(crate) fn close_page(&self, i: usize) {
        (self.owner(i).report)(PageReport::Closed);
    }

    /// The `i`th page reports a download.
    pub(crate) fn download(&self, i: usize, news: DownloadNews) {
        (self.owner(i).report)(PageReport::Download(news));
    }

    /// The human has these tabs open, for `take_tab`.
    pub(crate) fn set_human_tabs(&self, tabs: &[tandem_core::TabId]) {
        *self.human.lock().unwrap_or_else(PoisonError::into_inner) = tabs
            .iter()
            .map(|&id| HumanTab {
                id,
                url: "https://human.test/".to_owned(),
                title: "Human".to_owned(),
                active: false,
                left: false,
            })
            .collect();
    }

    /// One of the human's tabs is one an agent opened and left.
    pub(crate) fn set_left(&self, tab: tandem_core::TabId) {
        let mut human = self.human.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = human.iter_mut().find(|t| t.id == tab) {
            t.left = true;
        }
    }

    /// One of the human's tabs is at `url`.
    pub(crate) fn set_human_tab_url(&self, tab: tandem_core::TabId, url: &str) {
        let mut human = self.human.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = human.iter_mut().find(|t| t.id == tab) {
            url.clone_into(&mut t.url);
        }
    }

    fn page(&self, owner: PageOwner) -> Box<dyn Page> {
        self.page_of(owner, false)
    }

    fn page_of(&self, owner: PageOwner, taken: bool) -> Box<dyn Page> {
        self.owners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(owner);
        Box::new(RecordedPage {
            calls: Arc::clone(&self.calls),
            url: None,
            taken,
            snapshot: Arc::clone(&self.snapshot),
            fail_clears: Arc::clone(&self.fail_clears),
            passwords: Arc::clone(&self.passwords),
        })
    }
}

fn push(calls: &Calls, call: String) {
    calls
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(call);
}

#[async_trait]
impl EngineBackend for Recorder {
    async fn open_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        push(&self.calls, format!("open {}", request.owner.agent));
        if let Some(attention) = &self.prompt_on_open {
            (request.owner.attention)(attention.clone());
        }
        Ok(self.page(request.owner))
    }

    async fn human_tabs(&self) -> Vec<HumanTab> {
        self.human
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn take_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        let known = self
            .human
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|t| t.id == request.tab);
        if !known {
            return Err(EngineError::Refused("no such tab".to_owned()));
        }
        push(&self.calls, format!("take {}", request.owner.agent));
        Ok(self.page_of(request.owner, true))
    }

    fn close_page(&self, _tab: tandem_core::TabId) -> Result<(), EngineError> {
        push(&self.calls, "close".to_owned());
        Ok(())
    }
}

struct RecordedPage {
    calls: Calls,
    url: Option<Url>,
    taken: bool,
    snapshot: Arc<Mutex<Snapshot>>,
    fail_clears: Arc<AtomicBool>,
    passwords: Arc<AtomicBool>,
}

/// Dropping a page writes `release` for a taken tab and `drop` for one the agent
/// opened. Neither closes it: only `close_page`, written `close`, does.
impl Drop for RecordedPage {
    fn drop(&mut self) {
        let call = if self.taken { "release" } else { "drop" };
        push(&self.calls, call.to_owned());
    }
}

#[async_trait]
impl Page for RecordedPage {
    async fn act(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        let call = match &action {
            Action::Navigate { url } => {
                self.url = Some(url.clone());
                format!("navigate {url}")
            }
            // A button that closes its own page, as a popup's "Allow" does.
            Action::Click { target, .. } if target.as_str() == "closes" => {
                return Err(EngineError::Closed);
            }
            Action::Click { target, .. } => format!("click {target}"),
            Action::Type { target, text, .. } => format!("type {target} {text}"),
            Action::Upload { paths, .. } => format!("upload {}", paths[0].display()),
            other => other.name().to_owned(),
        };
        push(&self.calls, call);
        Ok(ActionResult::at(self.url.clone(), ""))
    }

    async fn snapshot(&mut self, _options: SnapshotOptions) -> Result<Snapshot, EngineError> {
        push(&self.calls, "snapshot".to_owned());
        Ok(self
            .snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    async fn screenshot(&mut self, _options: ScreenshotOptions) -> Result<Screenshot, EngineError> {
        push(&self.calls, "screenshot".to_owned());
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

    async fn evaluate(&mut self, script: Evaluate) -> Result<Value, EngineError> {
        let expression = script.expression();
        push(&self.calls, format!("evaluate {expression}"));
        Ok(Value::String(expression))
    }

    /// Only a script that starts with `read` or `[` reads.
    async fn read(&mut self, script: Evaluate) -> Result<Option<Value>, EngineError> {
        let expression = script.expression();
        push(&self.calls, format!("read {expression}"));
        if expression.starts_with('[') {
            return Ok(Some(Value::Bool(!self.passwords.load(Ordering::Relaxed))));
        }
        Ok(expression
            .starts_with("read")
            .then_some(Value::String(expression)))
    }

    async fn clear_secrets(&mut self) -> Result<(), EngineError> {
        push(&self.calls, "clear_secrets".to_owned());
        if self.fail_clears.load(Ordering::Relaxed) {
            return Err(EngineError::Timeout("clearing".to_owned()));
        }
        Ok(())
    }

    async fn shed_scripts(&mut self) -> Result<(), EngineError> {
        push(&self.calls, "shed_scripts".to_owned());
        Ok(())
    }

    async fn frame(&mut self) -> Result<tandem_core::trail::Frame, EngineError> {
        push(&self.calls, "frame".to_owned());
        Ok(tandem_core::trail::Frame {
            jpeg: vec![0xff, 0xd8],
            width: 1,
            height: 1,
            mark: None,
        })
    }

    async fn dev_log(
        &mut self,
        query: tandem_core::DevLogQuery,
    ) -> Result<tandem_core::DevLog, EngineError> {
        push(&self.calls, format!("dev_log {:?}", query.since));
        Ok(tandem_core::DevLog {
            console: vec!["error: boom (/app.js:1)".to_owned()],
            network: Vec::new(),
            note: None,
        })
    }

    async fn preview_tailor(
        &mut self,
        tailor: Option<tandem_core::ActiveTailor>,
    ) -> Result<Vec<String>, EngineError> {
        let css = tailor.map(|t| t.css);
        push(&self.calls, format!("preview_tailor {css:?}"));
        Ok(Vec::new())
    }
}
