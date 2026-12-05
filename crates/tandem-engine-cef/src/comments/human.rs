//! Comment mode on one of the human's tabs.
//!
//! [`CommentMode::start`] attaches DevTools to the tab and turns on Chromium's inspect
//! mode, so the highlight follows the pointer and a click picks an element rather than
//! reaching the page. The pins live in an isolated world, set up again whenever the
//! page changes document. Dropping the [`CommentMode`] turns it all off and takes the
//! tab's DevTools session away, unless an agent took the tab meanwhile, in which case
//! only comment mode's own parts go and the agent keeps its session.
//!
//! The work runs on a small runtime of its own, since the human's tabs have no other.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};
use tandem_engine::EngineError;
use tokio::sync::{broadcast, mpsc};

use super::{CommentEvent, Picked, Pin};
use crate::agent::pointer::reply;
use crate::embed::BrowserHandle;
use crate::embed::devtools::DevTools;

/// How often the pins are checked against the page, for pages that change and for a
/// new document.
const TICK: Duration = Duration::from_millis(500);

/// Receives what comment mode says. Called on comment mode's own thread.
pub type CommentEvents = Arc<dyn Fn(CommentEvent) + Send + Sync>;

/// The runtime comment mode runs on, made on first use.
static RUNTIME: LazyLock<Option<tokio::runtime::Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("tandem-comments")
        .enable_all()
        .build()
        .inspect_err(|error| tracing::warn!(%error, "comment mode has no runtime"))
        .ok()
});

enum Command {
    Pins(Vec<Pin>),
    Select(Option<String>),
}

/// Comment mode on one tab. Dropping it ends the mode.
#[derive(Debug)]
pub struct CommentMode {
    tx: mpsc::UnboundedSender<Command>,
}

impl CommentMode {
    /// Turns comment mode on in `browser`'s page. `events` hears each pick and which
    /// pins were found.
    #[must_use]
    pub fn start(browser: BrowserHandle, events: CommentEvents) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        match RUNTIME.as_ref() {
            Some(rt) => {
                rt.spawn(run(browser, rx, events));
            }
            None => events(CommentEvent::Ended),
        }
        Self { tx }
    }

    /// Shows these pins on the page, replacing the ones before.
    pub fn set_pins(&self, pins: Vec<Pin>) {
        let _ = self.tx.send(Command::Pins(pins));
    }

    /// Scrolls to one comment's element, outlines it and reports where it is with
    /// [`CommentEvent::Showing`]. `None` takes the outline away.
    pub fn select(&self, id: Option<&str>) {
        let _ = self.tx.send(Command::Select(id.map(str::to_owned)));
    }
}

/// The isolated world, once made in the current document.
struct World {
    devtools: DevTools,
    context: Option<i64>,
}

impl World {
    /// Evaluates `expression` in the world, making it first if the document changed.
    /// Returns the value, and whether the world was new.
    async fn eval(&mut self, expression: &str) -> Result<(Value, bool), EngineError> {
        let mut fresh = false;
        for _ in 0..2 {
            let context = match self.context {
                Some(c) => c,
                None => {
                    let c = self.make().await?;
                    fresh = true;
                    c
                }
            };
            let params = json!({
                "expression": expression,
                "contextId": context,
                "returnByValue": true,
            });
            match self.devtools.call("Runtime.evaluate", params).await {
                Ok(reply) => {
                    let value = reply::returned(&reply).map_err(EngineError::Script)?;
                    return Ok((value, fresh));
                }
                // The context went with its document. Make the world again.
                Err(EngineError::Script(_)) => self.context = None,
                Err(other) => return Err(other),
            }
        }
        Err(EngineError::Script(
            "the page has no world for pins".to_owned(),
        ))
    }

    /// The world's context, made first if the document changed.
    async fn context(&mut self) -> Result<i64, EngineError> {
        match self.context {
            Some(c) => Ok(c),
            None => self.make().await,
        }
    }

    async fn make(&mut self) -> Result<i64, EngineError> {
        let tree = self.devtools.call("Page.getFrameTree", Value::Null).await?;
        let frame = tree
            .get("frameTree")
            .and_then(|t| t.get("frame"))
            .and_then(|f| f.get("id"))
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::Script("the page has no frame".to_owned()))?
            .to_owned();
        let made = self
            .devtools
            .call(
                "Page.createIsolatedWorld",
                json!({ "frameId": frame, "worldName": super::WORLD }),
            )
            .await?;
        let context = made
            .get("executionContextId")
            .and_then(Value::as_i64)
            .ok_or_else(|| EngineError::Script("no world for pins".to_owned()))?;
        let params = json!({ "expression": super::install(), "contextId": context });
        self.devtools.call("Runtime.evaluate", params).await?;
        self.context = Some(context);
        Ok(context)
    }
}

async fn run(
    browser: BrowserHandle,
    mut rx: mpsc::UnboundedReceiver<Command>,
    events: CommentEvents,
) {
    let devtools = match DevTools::attach(browser.clone()).await {
        Ok(d) => d,
        Err(error) => {
            tracing::warn!(%error, "comment mode could not reach the page");
            events(CommentEvent::Ended);
            return;
        }
    };
    let Ok(mut page_events) = devtools.events() else {
        events(CommentEvent::Ended);
        return;
    };
    for method in ["DOM.enable", "Overlay.enable"] {
        if let Err(error) = devtools.call(method, Value::Null).await {
            tracing::warn!(%error, method, "comment mode could not start");
            events(CommentEvent::Ended);
            stop(&browser, &devtools).await;
            return;
        }
    }
    // Picking stays on the whole time. A click elsewhere moves to that element.
    pick(&devtools, true).await;
    let mut world = World {
        devtools: devtools.clone(),
        context: None,
    };
    let mut pins: Vec<Pin> = Vec::new();
    let mut found: Option<Vec<String>> = None;
    let mut tick = tokio::time::interval(TICK);
    tracing::info!("comment mode on");
    loop {
        tokio::select! {
            command = rx.recv() => match command {
                None => break,
                Some(Command::Pins(next)) => {
                    pins = next;
                    let ids = world.eval(&super::set_pins(&pins)).await;
                    note_found(ids.ok().and_then(|(v, _)| super::found_ids(&v)), &mut found, &events);
                }
                Some(Command::Select(id)) => {
                    match world.eval(&super::select(id.as_deref())).await {
                        Ok((value, _)) => {
                            if let (Some(id), Some((view, viewport))) = (id, super::shown(&value)) {
                                events(CommentEvent::Showing { id, view, viewport });
                            }
                        }
                        Err(error) => tracing::debug!(%error, "could not show a comment's element"),
                    }
                }
            },
            event = page_events.recv() => match event {
                Ok(e) if e.method == "Overlay.inspectNodeRequested" && e.session.is_none() => {
                    let Some(backend) = super::picked_node(&e.params) else { continue };
                    // An element that has a comment opens it rather than starting one.
                    if let Some((id, view, viewport)) = existing(&devtools, &mut world, backend).await {
                        let _ = world.eval(&super::select(Some(&id))).await;
                        events(CommentEvent::Showing { id, view, viewport });
                        continue;
                    }
                    match picked(&devtools, &mut world, backend).await {
                        Ok(p) => events(CommentEvent::Picked(Box::new(p))),
                        Err(error) => tracing::info!(%error, "could not read the picked element"),
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => {
                    events(CommentEvent::Ended);
                    return;
                }
            },
            _ = tick.tick() => {
                let expression = "globalThis.__tandemPins ? __tandemPins.found() : null";
                match world.eval(expression).await {
                    Ok((value, fresh)) => {
                        if fresh {
                            // A new document: put the pins back and pick again.
                            let ids = world.eval(&super::set_pins(&pins)).await;
                            note_found(ids.ok().and_then(|(v, _)| super::found_ids(&v)), &mut found, &events);
                            pick(&devtools, true).await;
                        } else {
                            note_found(super::found_ids(&value), &mut found, &events);
                        }
                    }
                    Err(EngineError::Closed) => {
                        events(CommentEvent::Ended);
                        return;
                    }
                    Err(error) => tracing::debug!(%error, "pins not checked"),
                }
            }
        }
    }
    let _ = world
        .eval("globalThis.__tandemPins && __tandemPins.clear()")
        .await;
    stop(&browser, &devtools).await;
    tracing::info!("comment mode off");
}

fn note_found(ids: Option<Vec<String>>, last: &mut Option<Vec<String>>, events: &CommentEvents) {
    if let Some(ids) = ids
        && last.as_ref() != Some(&ids)
    {
        *last = Some(ids.clone());
        events(CommentEvent::Found(ids));
    }
}

async fn pick(devtools: &DevTools, on: bool) {
    if !on {
        let _ = devtools.call("Overlay.hideHighlight", Value::Null).await;
    }
    if let Err(error) = devtools
        .call("Overlay.setInspectMode", super::inspect(on))
        .await
    {
        tracing::debug!(%error, on, "inspect mode not changed");
    }
}

/// The comment on the element the human clicked, if it has one, with where it is.
async fn existing(
    devtools: &DevTools,
    world: &mut World,
    backend: i64,
) -> Option<(
    String,
    tandem_core::comment::Rect,
    tandem_core::comment::Size,
)> {
    let context = world.context().await.ok()?;
    let node = devtools
        .call(
            "DOM.resolveNode",
            json!({ "backendNodeId": backend, "executionContextId": context }),
        )
        .await
        .ok()?;
    let call = json!({
        "objectId": reply::object_id(&node)?,
        "functionDeclaration": super::EXISTING,
        "returnByValue": true,
    });
    let value = reply::returned(&devtools.call("Runtime.callFunctionOn", call).await.ok()?).ok()?;
    let id = value.get("id")?.as_str()?.to_owned();
    let (view, viewport) = super::shown(&value)?;
    Some((id, view, viewport))
}

/// Everything a comment keeps of the element the human picked.
async fn picked(
    devtools: &DevTools,
    world: &mut World,
    backend: i64,
) -> Result<Picked, EngineError> {
    let script = |m: &str| EngineError::Script(m.to_owned());
    let node = devtools
        .call("DOM.resolveNode", json!({ "backendNodeId": backend }))
        .await?;
    let object = reply::object_id(&node).ok_or_else(|| script("the element is gone"))?;
    let call = json!({
        "objectId": object,
        "functionDeclaration": super::describe_function(),
        "returnByValue": true,
    });
    let reply = devtools.call("Runtime.callFunctionOn", call).await?;
    let value = reply::returned(&reply).map_err(EngineError::Script)?;
    let ax = devtools
        .call(
            "Accessibility.getPartialAXTree",
            json!({ "backendNodeId": backend, "fetchRelatives": true }),
        )
        .await
        .unwrap_or(Value::Null);
    let label = reply::ax_chain(&ax, backend).into_iter().next();
    let (role, name) = label.map(|l| (l.role, l.name)).unwrap_or_default();
    let (target, view, viewport) =
        super::described(&value, &role, &name).ok_or_else(|| script("the element has no box"))?;
    let context = super::context(&ax, backend);
    // The highlight and the pins stay out of the picture.
    pick(devtools, false).await;
    let _ = world
        .eval("globalThis.__tandemPins && __tandemPins.hide(true)")
        .await;
    let screenshot = devtools
        .call("Page.captureScreenshot", super::shot(&target.rect))
        .await
        .ok()
        .and_then(|r| {
            let data = r.get("data")?.as_str()?;
            base64::engine::general_purpose::STANDARD.decode(data).ok()
        });
    let _ = world
        .eval("globalThis.__tandemPins && __tandemPins.hide(false)")
        .await;
    pick(devtools, true).await;
    let (page, _) = world
        .eval("({ url: location.href, title: document.title })")
        .await?;
    let text = |k: &str| {
        page.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    Ok(Picked {
        url: text("url"),
        title: text("title"),
        target,
        context,
        viewport,
        view,
        screenshot,
    })
}

/// Turns comment mode's parts off. The DevTools session goes too, unless an agent
/// holds the tab now and needs it.
async fn stop(browser: &BrowserHandle, devtools: &DevTools) {
    pick(devtools, false).await;
    if browser.has_owner() {
        return;
    }
    for method in ["Overlay.disable", "DOM.disable"] {
        let _ = devtools.call(method, Value::Null).await;
    }
    crate::embed::devtools::forget_unowned(browser);
}
