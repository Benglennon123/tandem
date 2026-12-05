//! What an agent's page does past the accessibility tree: answer dialogs, click a
//! point and take screenshots. See ADR 0027.

use std::future::Future;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tandem_core::action::{Modifier, MouseButton};
use tandem_core::trail::{Frame, MarkShape};
use tandem_core::{
    ActionResult, DialogAnswer, NodeRef, OpenDialog, Screenshot, ScreenshotOptions, Snapshot,
};
use tandem_engine::EngineError;
use tokio::sync::broadcast;

use super::capture::{self, Area, Region};
use super::page::AgentPage;
use super::pointer::geometry::{Point, Rect, shift};
use super::pointer::{mouse, reply};
use super::replay;
use super::snapshot::refs::Located;
use crate::embed::BrowserHandle;
use crate::embed::devtools::{DevTools, Event};
use crate::embed::jsdialog;

/// The DevTools event for a dialog opening.
const DIALOG_OPENING: &str = "Page.javascriptDialogOpening";
/// How often a wait checks for a dialog, in case its DevTools event never comes.
const DIALOG_POLL: Duration = Duration::from_millis(100);

/// Resolves once a dialog is open in the browser.
async fn dialog_opened(browser: &BrowserHandle, mut events: broadcast::Receiver<Event>) {
    let event = async {
        loop {
            match events.recv().await {
                Ok(event) if event.method == DIALOG_OPENING => return,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => std::future::pending::<()>().await,
            }
        }
    };
    let poll = async {
        loop {
            tokio::time::sleep(DIALOG_POLL).await;
            if let Ok(Some(_)) = browser.call(|live| jsdialog::current(live.id())).await {
                return;
            }
        }
    };
    tokio::select! {
        () = event => {}
        () = poll => {}
    }
}

fn script(message: impl Into<String>) -> EngineError {
    EngineError::Script(message.into())
}

impl AgentPage {
    /// Runs `work`, unless a dialog opens first, and then returns `None`. A dialog
    /// blocks the page's script, so DevTools replies and settling that need it would
    /// wait until the agent answers.
    pub(super) async fn unless_dialog<T>(
        browser: BrowserHandle,
        events: broadcast::Receiver<Event>,
        work: impl Future<Output = Result<T, EngineError>>,
    ) -> Result<Option<T>, EngineError> {
        tokio::select! {
            done = work => done.map(Some),
            () = dialog_opened(&browser, events) => Ok(None),
        }
    }

    /// The dialog open in this tab, if any.
    pub(super) async fn open_dialog(&self) -> Result<Option<OpenDialog>, EngineError> {
        self.browser.call(|live| jsdialog::current(live.id())).await
    }

    /// Fails while a dialog is open.
    pub(super) async fn blocked(&self) -> Result<(), EngineError> {
        match self.open_dialog().await? {
            Some(dialog) => Err(EngineError::Refused(dialog.blocks())),
            None => Ok(()),
        }
    }

    /// Answers the open dialog. One-line error when none is open or the answer does
    /// not fit it.
    pub(super) async fn answer_dialog(&self, answer: DialogAnswer) -> Result<(), EngineError> {
        self.browser
            .call(move |live| jsdialog::answer(live.id(), answer))
            .await?
            .map_err(EngineError::Refused)
    }

    /// A snapshot of a tab whose dialog blocks the page: the dialog's line alone.
    pub(super) async fn dialog_snapshot(&self) -> Result<Option<Snapshot>, EngineError> {
        Ok(self.open_dialog().await?.map(|dialog| Snapshot {
            text: dialog.line(),
            ..Snapshot::default()
        }))
    }

    /// Lets the page settle after a dialog was answered.
    pub(super) async fn after_dialog(&mut self) -> Result<ActionResult, EngineError> {
        let mut watch = self.watch().await?;
        watch.quick();
        self.settled(watch).await?;
        self.result().await
    }

    /// Clicks a point in the viewport, in CSS pixels.
    pub(super) async fn click_at(
        &mut self,
        (x, y): (u32, u32),
        button: MouseButton,
        count: u8,
        modifiers: &[Modifier],
    ) -> Result<ActionResult, EngineError> {
        let devtools = self.devtools().await?;
        let view = viewport(&devtools).await?;
        let at = Point {
            x: f64::from(x),
            y: f64::from(y),
        };
        if at.x >= view.width || at.y >= view.height {
            return Err(EngineError::Refused(format!(
                "{x}, {y} is outside the viewport, which is {} by {} CSS px",
                view.width as u32, view.height as u32
            )));
        }
        let events = mouse::click(at, button, count, mouse::modifier_mask(modifiers));
        self.send(events, None).await
    }

    /// Captures the viewport, the whole page or one node as a small JPEG.
    pub(super) async fn capture(
        &mut self,
        options: ScreenshotOptions,
    ) -> Result<Screenshot, EngineError> {
        self.blocked().await?;
        let element = match &options.node_ref.clone() {
            Some(node_ref) => Some(self.node_box(node_ref).await?),
            None => None,
        };
        let devtools = self.devtools().await?;
        let metrics = devtools.call("Page.getLayoutMetrics", Value::Null).await?;
        let layout = capture::layout(&metrics).ok_or_else(|| script("the page has no layout"))?;
        let region = match element {
            // Box model quads are in viewport coordinates. The clip is in the page's.
            Some(r) => Region::Element(Area {
                x: r.x + layout.viewport.x,
                y: r.y + layout.viewport.y,
                width: r.width,
                height: r.height,
            }),
            None if options.full_page => Region::FullPage,
            None => Region::Viewport,
        };
        let plan = capture::plan(region, layout).map_err(EngineError::Refused)?;
        let reply = devtools
            .call("Page.captureScreenshot", capture::params(&plan))
            .await?;
        let bytes = capture::image(&reply).map_err(EngineError::Script)?;
        Ok(Screenshot {
            mime: "image/jpeg".to_owned(),
            bytes,
            width: plan.size.0,
            height: plan.size.1,
            map: plan.map,
            cut: plan.cut,
        })
    }

    /// A node's border box, in viewport CSS pixels.
    async fn node_box(&mut self, node_ref: &NodeRef) -> Result<Rect, EngineError> {
        let located = self.locate(node_ref).await?;
        self.box_of(&located)
            .await?
            .ok_or_else(|| script(format!("{node_ref} has no box on the page")))
    }

    /// A located node's border box, in viewport CSS pixels. `None` when it has none.
    async fn box_of(&mut self, located: &Located) -> Result<Option<Rect>, EngineError> {
        let devtools = self.frame_devtools(located).await?;
        let offset = self.frame_offset(located.session.as_deref()).await?;
        let node = json!({ "backendNodeId": located.backend });
        let model = devtools.call("DOM.getBoxModel", node).await?;
        Ok(reply::border_quad(&model).and_then(|quad| Rect::from_quad(&shift(&quad, offset))))
    }

    /// Notes the node an action acts on, so its frame can mark it.
    pub(super) fn aimed_at(&mut self, located: &Located, shape: MarkShape) {
        self.aimed = Some((located.clone(), shape));
    }

    /// Captures the viewport for the human's replay, marked where the last action
    /// happened if its node is still in view. See ADR 0034.
    pub(super) async fn replay_frame(&mut self) -> Result<Frame, EngineError> {
        let started = Instant::now();
        self.blocked().await?;
        let devtools = self.devtools().await?;
        let metrics = devtools.call("Page.getLayoutMetrics", Value::Null).await?;
        let layout = capture::layout(&metrics).ok_or_else(|| script("the page has no layout"))?;
        let plan = replay::plan(layout).map_err(EngineError::Refused)?;
        let mut mark = None;
        if let Some((located, shape)) = self.aimed.clone() {
            // A node gone, as after a click that loaded a page, gets no mark.
            if let Ok(Some(target)) = self.box_of(&located).await {
                mark = replay::mark(shape, target, &plan);
            }
        }
        let reply = devtools
            .call("Page.captureScreenshot", capture::params(&plan))
            .await?;
        let jpeg = capture::image(&reply).map_err(EngineError::Script)?;
        tracing::debug!(
            ms = started.elapsed().as_millis(),
            bytes = jpeg.len(),
            "replay frame"
        );
        Ok(Frame {
            jpeg,
            width: plan.size.0,
            height: plan.size.1,
            mark,
        })
    }
}

/// The layout viewport, in CSS pixels.
async fn viewport(devtools: &DevTools) -> Result<Rect, EngineError> {
    let metrics = devtools.call("Page.getLayoutMetrics", Value::Null).await?;
    reply::viewport(&metrics).ok_or_else(|| script("the page has no viewport"))
}
