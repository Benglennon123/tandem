//! The CEF side of an agent's page.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{Value, json};
use tandem_core::trail::{Frame, MarkShape};
use tandem_core::wait::{WAIT_POLL, WaitFor};
use tandem_core::{
    Action, ActionResult, DialogAnswer, Evaluate, Screenshot, ScreenshotOptions, Snapshot,
    SnapshotMode, SnapshotOptions,
};
use tandem_engine::{EngineError, Page, PageOwner};
use tokio::sync::broadcast;
use url::Url;

use super::inflight::Tracked;
use super::navigation::{self, Started};
use super::requests;
use super::snapshot::Entry;
use super::snapshot::baseline::Baseline;
use super::snapshot::diff;
use super::snapshot::refs::{Located, Refs};
use super::update::Kept;
use crate::embed::devtools::{DevTools, Event};
use crate::embed::{BrowserHandle, EmbeddedBrowser, LiveBrowser, post_to_ui, started_in};

/// How long an action that began a download waits for the download to start.
const DOWNLOAD_START: Duration = Duration::from_secs(2);

/// How long a navigation may take before the agent hears it timed out.
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);

fn unsupported(what: &str) -> EngineError {
    EngineError::Unsupported {
        what: what.to_owned(),
    }
}

/// Waits for the first event `done` accepts, for up to [`LOAD_TIMEOUT`].
async fn until(
    events: &mut broadcast::Receiver<Event>,
    what: &str,
    mut done: impl FnMut(&str, &Value) -> bool,
) -> Result<(), EngineError> {
    let wait = async {
        loop {
            match events.recv().await {
                Ok(event) if done(&event.method, &event.params) => return Ok(()),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return Err(EngineError::Closed),
            }
        }
    };
    tokio::time::timeout(LOAD_TIMEOUT, wait)
        .await
        .map_err(|_| EngineError::Timeout(what.to_owned()))?
}

/// Waits until `deadline` for the first event `done` accepts. False if none came.
async fn until_by(
    events: &mut broadcast::Receiver<Event>,
    deadline: Instant,
    done: impl FnMut(&str, &Value) -> bool,
) -> bool {
    let left = deadline.saturating_duration_since(Instant::now());
    tokio::time::timeout(left, until(events, "", done))
        .await
        .is_ok_and(|r| r.is_ok())
}

/// An agent's page: a tab in the chrome, or a popup another agent page opened.
#[derive(Debug)]
pub struct AgentPage {
    pub(super) browser: BrowserHandle,
    devtools: Option<DevTools>,
    /// `Page.enable` and lifecycle events are on.
    page_events_on: bool,
    /// A popup's browser, which this page owns. The chrome owns a tab's.
    popup: Option<EmbeddedBrowser>,
    /// The last action's navigation was taken over, most likely by a download.
    maybe_download: bool,
    /// `DOM.enable` and `Accessibility.enable` are on.
    pub(super) ax_on: bool,
    /// `Network.enable` and `Performance.enable` are on, for settling.
    pub(super) settle_on: bool,
    /// `Target.setAutoAttach` is on, so out-of-process frames attach.
    pub(super) attach_on: bool,
    /// Frame sessions that have their domains on.
    pub(super) prepared: HashSet<String>,
    /// Frame numbers and what each ref pointed to.
    pub(super) refs: Refs,
    /// The last snapshot's lines, which action results diff against.
    pub(super) baseline: Option<Baseline>,
    /// Every node with a ref at the last read, so an action on one skips a read.
    pub(super) known: Vec<Entry>,
    /// The main frame's tree from the last read, for reading only what changed.
    pub(super) kept: Option<Kept>,
    /// The page's requests in flight, once `Network` events are on.
    pub(super) network: Option<Tracked>,
    /// The last action, when its result said nothing changed, and how many times in a
    /// row it did.
    pub(super) idle_action: Option<(Action, u32)>,
    /// The node the last action acted on, and how its frame marks it.
    pub(super) aimed: Option<(Located, MarkShape)>,
    /// Scripts a tailor preview added for new documents, to take off again.
    pub(super) previews: Vec<String>,
    /// The last document an agent's script ran in, by its loader. See [`super::fresh`].
    pub(super) scripted: Option<String>,
    /// The document that held a password when the agent gained the tab, by its loader,
    /// until it is loaded again. See [`super::secrets`].
    pub(super) held_password: Option<String>,
}

impl AgentPage {
    /// Wraps the browser of an agent's tab, one it opened or one it took. Its dialogs
    /// and permission prompts name `owner`, and pause the agent while the human
    /// answers. Dropping the page hands the tab to the human: it names no agent, and
    /// loses what the agent turned on. See [`crate::embed::devtools::release`].
    #[must_use]
    pub fn new(browser: BrowserHandle, owner: PageOwner) -> Self {
        browser.set_owner(owner);
        // An agent's clicks land at once, so its tab loads no link ahead.
        crate::link_ahead::browser::hold(&browser, true);
        // An agent never fills or saves a password. See `passwords`.
        crate::passwords::follow_owner(&browser);
        // Nor signs in with FedCM. See `fedcm`.
        crate::fedcm::follow_owner(&browser);
        // Nor with a passkey. See `passkey_gate`.
        crate::passkey_gate::follow_owner(&browser);
        Self {
            browser,
            devtools: None,
            page_events_on: false,
            popup: None,
            maybe_download: false,
            ax_on: false,
            settle_on: false,
            attach_on: false,
            prepared: HashSet::new(),
            refs: Refs::default(),
            baseline: None,
            known: Vec::new(),
            kept: None,
            network: None,
            idle_action: None,
            aimed: None,
            previews: Vec::new(),
            scripted: None,
            held_password: None,
        }
    }

    /// Wraps a popup an agent's page opened. Dropping the page closes the popup.
    pub(crate) fn popup(browser: EmbeddedBrowser, owner: PageOwner) -> Self {
        let mut page = Self::new(browser.handle(), owner);
        page.popup = Some(browser);
        page
    }

    /// The page's DevTools, attached on first use. Focus is emulated from then on, so
    /// the page counts as focused, as a page a person uses does, though its window is
    /// in the background: `document.hasFocus()` is true, and key and text input reach
    /// it. Handing a tab back turns it off.
    pub(crate) async fn devtools(&mut self) -> Result<DevTools, EngineError> {
        if let Some(devtools) = &self.devtools {
            return Ok(devtools.clone());
        }
        let devtools = DevTools::attach(self.browser.clone()).await?;
        devtools
            .call(
                "Emulation.setFocusEmulationEnabled",
                json!({ "enabled": true }),
            )
            .await?;
        self.devtools = Some(devtools.clone());
        Ok(devtools)
    }

    /// The page's DevTools, with page and lifecycle events on.
    pub(super) async fn page_events(&mut self) -> Result<DevTools, EngineError> {
        let devtools = self.devtools().await?;
        if !self.page_events_on {
            devtools.call("Page.enable", Value::Null).await?;
            devtools
                .call("Page.setLifecycleEventsEnabled", json!({ "enabled": true }))
                .await?;
            self.page_events_on = true;
        }
        Ok(devtools)
    }

    /// Loads `url`, waits for its document's `load`, then for the page to settle, as
    /// an app that fetches or draws its content after `load` does.
    pub(super) async fn navigate(&mut self, url: Url) -> Result<ActionResult, EngineError> {
        // A new document, maybe in a new process, numbers its nodes afresh.
        self.known.clear();
        self.track_network(true).await?;
        let mut watch = self.watch().await?;
        watch.after_load();
        let devtools = self.page_events().await?;
        // Subscribe first: the load can fire before the reply is read.
        let mut events = devtools.events()?;
        let reply = devtools
            .call("Page.navigate", json!({ "url": url.as_str() }))
            .await?;
        match navigation::started(&reply) {
            Started::Failed(reason) => {
                let reason = requests::explain(&url, reason);
                return Err(EngineError::Navigation { url, reason });
            }
            Started::Done => {}
            // Most likely a download. Its start event follows the reply.
            Started::Aborted => self.maybe_download = true,
            Started::Document { frame, mut loader } => {
                let what = format!("{url} to load");
                until(&mut events, &what, |method, params| {
                    // The page's script may start another document before this one
                    // loads, as YouTube does. Wait for that one instead.
                    if let Some(next) = navigation::replaced_by(method, params, &frame) {
                        loader = next;
                    }
                    navigation::is_load(method, params, &frame, &loader)
                })
                .await?;
                self.settled(watch).await?;
            }
        }
        self.result().await
    }

    /// Goes one step back or forward in history, or reloads, and waits until the page
    /// settles.
    async fn step(&mut self, action: &Action) -> Result<ActionResult, EngineError> {
        self.known.clear();
        let devtools = self.page_events().await?;
        let tree = devtools.call("Page.getFrameTree", Value::Null).await?;
        let frame = navigation::main_frame(&tree).ok_or(EngineError::Closed)?;
        let mut events = devtools.events()?;
        match action {
            Action::Reload => {
                devtools.call("Page.reload", Value::Null).await?;
            }
            _ => {
                let forward = matches!(action, Action::Forward);
                let history = devtools
                    .call("Page.getNavigationHistory", Value::Null)
                    .await?;
                let Some(entry) = navigation::step_entry(&history, forward) else {
                    let (url, _) = navigation::current_entry(&history);
                    let url = url.ok_or(EngineError::Closed)?;
                    return Err(EngineError::Navigation {
                        url,
                        reason: format!("there is no page to go {} to", action.name()),
                    });
                };
                devtools
                    .call("Page.navigateToHistoryEntry", json!({ "entryId": entry }))
                    .await?;
            }
        }
        let what = format!("the page to {}", action.name());
        until(&mut events, &what, |method, params| {
            navigation::is_settled(method, params, &frame)
        })
        .await?;
        self.result().await
    }

    /// Polls the page until `wait` is met, or its timeout passes.
    async fn wait(&mut self, wait: WaitFor) -> Result<ActionResult, EngineError> {
        let deadline = Instant::now() + wait.timeout();
        loop {
            // A poll leaves the diff baseline alone, and sees every node.
            let snapshot = self.peek(SnapshotMode::Full).await?;
            if wait.is_met(&snapshot.nodes) {
                return self.result().await;
            }
            // Read as it goes, so a long wait loses no events.
            let network = self.network().await;
            if Instant::now() + WAIT_POLL > deadline {
                let after = network.after_timeout();
                return Err(EngineError::Timeout(format!(
                    "{}. {after}",
                    wait.describe()
                )));
            }
            tokio::time::sleep(WAIT_POLL).await;
        }
    }

    /// Where the page is now, from its history's current entry.
    pub(super) async fn result(&mut self) -> Result<ActionResult, EngineError> {
        let history = self
            .devtools()
            .await?
            .call("Page.getNavigationHistory", Value::Null)
            .await?;
        let (url, title) = navigation::current_entry(&history);
        Ok(ActionResult::at(url, title))
    }
}

impl Drop for AgentPage {
    fn drop(&mut self) {
        if let Some(browser) = self.popup.take() {
            // Closing a browser is UI thread work.
            post_to_ui(move || drop(browser));
        } else {
            // A tab stays open for the human, opened by the agent or taken.
            crate::embed::devtools::release(&self.browser);
        }
    }
}

impl AgentPage {
    /// Runs one action. If it started a download, waits until the download handler
    /// has it, so this action's result names it.
    async fn run(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        let mut events = self.page_events().await?.events()?;
        let id = self.browser.call(LiveBrowser::id).await?;
        let before = self.browser.call(move |_| started_in(id)).await?;
        self.maybe_download = false;
        let result = self.dispatch(action).await?;
        let mut began = std::iter::from_fn(|| events.try_recv().ok())
            .any(|e| navigation::is_download_start(&e.method));
        let deadline = Instant::now() + DOWNLOAD_START;
        if !began && self.maybe_download {
            began = until_by(&mut events, deadline, |method, _| {
                navigation::is_download_start(method)
            })
            .await;
        }
        if began {
            while self.browser.call(move |_| started_in(id)).await? == before
                && Instant::now() < deadline
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        Ok(result)
    }

    async fn dispatch(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        match action {
            Action::Navigate { url } => self.navigate(url).await,
            Action::Back | Action::Forward | Action::Reload => self.step(&action).await,
            Action::Click {
                target,
                button,
                count,
                modifiers,
            } => self.click(&target, button, count, &modifiers).await,
            Action::Hover { target } => self.hover(&target).await,
            Action::Drag { from, to } => self.drag(&from, &to).await,
            Action::Scroll {
                target,
                to,
                pages,
                percent,
            } => self.scroll(target.as_ref(), to, pages, percent).await,
            Action::Type {
                target,
                text,
                mode,
                submit,
            } => self.type_text(&target, &text, mode, submit).await,
            Action::PressKey { key, target } => self.press_key(&key, target.as_ref()).await,
            Action::Fill { fields } => self.fill(&fields).await,
            Action::Select { target, values } => self.select(&target, &values).await,
            Action::Upload { target, paths } => self.upload(&target, &paths).await,
            Action::ClickAt {
                x,
                y,
                button,
                count,
                modifiers,
            } => self.click_at((x, y), button, count, &modifiers).await,
            // `act` answered it. What is left is the page's reaction.
            Action::HandleDialog { .. } => self.after_dialog().await,
            Action::Wait { .. } => match WaitFor::of(&action) {
                Some(Ok(wait)) => self.wait(wait).await,
                Some(Err(e)) => Err(EngineError::Script(e.to_string())),
                None => Err(unsupported("wait")),
            },
        }
    }
}

#[async_trait]
impl Page for AgentPage {
    async fn act(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        self.aimed = None;
        // While a dialog is open, the only action is to answer it. The answer goes
        // first, so the race below sees only a dialog the page opens next.
        if let Action::HandleDialog { accept, text } = &action {
            let answer = DialogAnswer {
                accept: *accept,
                text: text.clone(),
            };
            self.answer_dialog(answer).await?;
        } else {
            self.blocked().await?;
        }
        // Going elsewhere leaves a browser page, so it is let through. Where it lands
        // is checked once it ran.
        if !matches!(
            action,
            Action::Back | Action::Forward | Action::Navigate { .. }
        ) {
            self.off_browser_pages().await?;
        }
        if let Action::Navigate { url } = &action
            && tandem_core::nav::is_browser_page(url.as_str())
        {
            return Err(EngineError::Refused(format!(
                "{}: URLs are not allowed. Pass an http or https URL",
                url.scheme()
            )));
        }
        let events = self.page_events().await?.events()?;
        let browser = self.browser.clone();
        // A click on a dead button. Scrolls, keys and clicks at a point can do what
        // the outline does not show.
        let asked = matches!(action, Action::Click { .. }).then(|| action.clone());
        let ran = match Self::unless_dialog(browser, events, self.run(action)).await {
            Err(EngineError::Obscured { by, name, .. }) => {
                let inside = self.covering(&by, &name).await;
                return Err(EngineError::Obscured { by, name, inside });
            }
            ran => ran?,
        };
        // Nothing of a browser page the action reached goes back to the agent.
        self.off_browser_pages().await?;
        let mut result = match ran {
            Some(result) => result,
            // A dialog opened mid-action. The page is held until the agent answers.
            None => self.result().await?,
        };
        result.dialog = self.open_dialog().await?;
        let mut idle = false;
        if result.dialog.is_none() {
            match self.changes().await {
                Ok(changes) => {
                    idle = changes.as_ref().is_some_and(|(_, same)| *same);
                    result.snapshot = changes.map(|(snapshot, _)| snapshot);
                }
                Err(error) => tracing::debug!(%error, "no changes for the result"),
            }
        }
        let before = match (&asked, &self.idle_action) {
            (Some(now), Some((last, times))) if now == last => *times,
            _ => 0,
        };
        if let Some(changes) = result.snapshot.as_mut().filter(|_| idle) {
            diff::note_repeat(&mut changes.text, before);
        }
        self.idle_action = asked.filter(|_| idle).map(|a| (a, before + 1));
        if self
            .idle_action
            .as_ref()
            .is_some_and(|(_, times)| *times >= diff::DEAD_END_AFTER)
        {
            return Err(EngineError::Refused(diff::DEAD_END.to_owned()));
        }
        Ok(result)
    }

    async fn snapshot(&mut self, options: SnapshotOptions) -> Result<Snapshot, EngineError> {
        self.off_browser_pages().await?;
        if let Some(snapshot) = self.dialog_snapshot().await? {
            // Nothing can be clicked while a dialog holds the page.
            return Ok(if options.at.is_some() {
                Snapshot::default()
            } else {
                snapshot
            });
        }
        if let Some((x, y)) = options.at {
            return self.under_point(x, y).await;
        }
        let mut snapshot = self.take_snapshot(&options).await?;
        // A whole-page look also lists a form's steps not shown yet, so one look plans
        // the whole form.
        if options.root.is_none() && options.query.is_none() {
            snapshot.text.push_str(&self.hidden_steps().await);
        }
        Ok(snapshot)
    }

    async fn screenshot(&mut self, options: ScreenshotOptions) -> Result<Screenshot, EngineError> {
        self.off_browser_pages().await?;
        self.capture(options).await
    }

    async fn evaluate(&mut self, script: Evaluate) -> Result<Value, EngineError> {
        self.off_browser_pages().await?;
        self.note_script().await?;
        self.run_script(script).await
    }

    async fn read(&mut self, script: Evaluate) -> Result<Option<Value>, EngineError> {
        self.off_browser_pages().await?;
        self.read_script(&script).await
    }

    async fn shed_scripts(&mut self) -> Result<(), EngineError> {
        self.shed_agent_scripts().await
    }

    async fn clear_secrets(&mut self) -> Result<(), EngineError> {
        self.clear_password_fields().await
    }

    async fn signed_in(&mut self) -> Result<bool, EngineError> {
        self.looks_signed_in().await
    }

    async fn dev_log(
        &mut self,
        query: tandem_core::DevLogQuery,
    ) -> Result<tandem_core::DevLog, EngineError> {
        self.off_browser_pages().await?;
        self.read_log(&query).await
    }

    async fn frame(&mut self) -> Result<Frame, EngineError> {
        self.replay_frame().await
    }

    async fn preview_tailor(
        &mut self,
        tailor: Option<tandem_core::ActiveTailor>,
    ) -> Result<Vec<String>, EngineError> {
        self.off_browser_pages().await?;
        if tailor.is_some() {
            self.note_script().await?;
        }
        self.preview(tailor).await
    }
}
