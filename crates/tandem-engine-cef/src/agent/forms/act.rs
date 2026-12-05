//! The CEF side of keyboard and form actions: type, press a key, select and upload.
//!
//! Text goes in through `Input.insertText` and keys through `Input.dispatchKeyEvent`,
//! Chromium's own text and key input. Focus emulation lets a page that is not in the
//! key window take them, so nothing here focuses the window or the app, and the chrome
//! never sees the input as the human's. Calls about a node go to its frame's
//! session, and the input itself to the page, which routes it to the focused frame.

use std::path::PathBuf;

use serde_json::{Value, json};
use tandem_core::action::TypeMode;
use tandem_core::trail::MarkShape;
use tandem_core::{ActionResult, NodeRef};
use tandem_engine::EngineError;

use super::chord::Chord;
use super::select::{self, Selected};
use super::state::{NodeState, state};
use super::text::{self, Insert, Prepared};
use crate::agent::AgentPage;
use crate::agent::pointer::reply;
use crate::embed::devtools::DevTools;

pub(super) fn script(message: impl Into<String>) -> EngineError {
    EngineError::Script(message.into())
}

/// Joins notes into one line, leaving out the missing ones.
pub(super) fn join(notes: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let notes: Vec<String> = notes.into_iter().flatten().collect();
    (!notes.is_empty()).then(|| notes.join(". "))
}

/// What the control `backend` holds now.
pub(super) async fn read_state(
    devtools: &DevTools,
    backend: i64,
) -> Result<NodeState, EngineError> {
    let object = resolve(devtools, backend).await?;
    Ok(NodeState::read(&call_on(devtools, state(&object)).await?))
}

/// A remote object for a node, for `Runtime.callFunctionOn`.
pub(super) async fn resolve(devtools: &DevTools, backend: i64) -> Result<String, EngineError> {
    let reply = devtools
        .call("DOM.resolveNode", json!({ "backendNodeId": backend }))
        .await?;
    reply::object_id(&reply).ok_or_else(|| script("the node is gone. Take a new snapshot"))
}

/// Runs a page function on a node and returns what it returned.
pub(super) async fn call_on(devtools: &DevTools, params: Value) -> Result<Value, EngineError> {
    let reply = devtools.call("Runtime.callFunctionOn", params).await?;
    reply::returned(&reply).map_err(script)
}

/// Presses and releases a chord.
pub(super) async fn press(devtools: &DevTools, chord: &Chord) -> Result<(), EngineError> {
    for event in chord.events() {
        devtools.call("Input.dispatchKeyEvent", event).await?;
    }
    Ok(())
}

/// Presses one named key, such as `Enter`.
pub(super) async fn press_named(devtools: &DevTools, key: &str) -> Result<(), EngineError> {
    let chord = Chord::parse(key).map_err(|e| script(e.to_string()))?;
    press(devtools, &chord).await
}

/// Focuses a node inside the page. The window and app keep their focus.
pub(super) async fn focus(devtools: &DevTools, backend: i64) -> Result<(), EngineError> {
    devtools
        .call("DOM.focus", json!({ "backendNodeId": backend }))
        .await
        .map(drop)
        .map_err(|_| script("the node can't take focus. Pass a field or a control"))
}

/// Puts `text` in a field: gets it ready, then inserts the text.
pub(super) async fn enter_text(
    devtools: &DevTools,
    backend: i64,
    mode: TypeMode,
    text: &str,
) -> Result<(), EngineError> {
    let object = resolve(devtools, backend).await?;
    let ready = call_on(devtools, text::prepare(&object, mode, text)).await?;
    match Prepared::read(&ready) {
        Prepared::Set => Ok(()),
        Prepared::Refused(why) => Err(script(why)),
        Prepared::Typed { prefix } => match text::insert(mode, &prefix, text) {
            Some(Insert::Text(all)) => devtools
                .call("Input.insertText", text::insert_text(&all))
                .await
                .map(drop),
            Some(Insert::Clear) => press_named(devtools, "Backspace").await,
            None => Ok(()),
        },
    }
}

impl AgentPage {
    /// The page's DevTools, with focus emulated so key and text input reach a page
    /// whose window is in the background.
    pub(super) async fn input_devtools(&mut self) -> Result<DevTools, EngineError> {
        let devtools = self.devtools().await?;
        devtools
            .call(
                "Emulation.setFocusEmulationEnabled",
                json!({ "enabled": true }),
            )
            .await?;
        Ok(devtools)
    }

    /// Types `text` into the field `target`, then presses Enter if `submit`.
    pub(in crate::agent) async fn type_text(
        &mut self,
        target: &NodeRef,
        text: &str,
        mode: TypeMode,
        submit: bool,
    ) -> Result<ActionResult, EngineError> {
        let located = self.locate(target).await?;
        self.aimed_at(&located, MarkShape::Box);
        let devtools = self.input_devtools().await?.at(located.session.clone());
        let backend = json!({ "backendNodeId": located.backend });
        if let Err(error) = devtools.call("DOM.scrollIntoViewIfNeeded", backend).await {
            tracing::debug!(%error, "scroll into view failed");
        }
        let watch = self.watch().await?;
        let committed = self.enter_field(&devtools, &located, mode, text).await?;
        if submit && !committed {
            press_named(&devtools, "Enter").await?;
        }
        self.settled(watch).await?;
        self.noted(located.note).await
    }

    /// Presses `key`, a key or chord, on `target` or on the focused node.
    pub(in crate::agent) async fn press_key(
        &mut self,
        key: &str,
        target: Option<&NodeRef>,
    ) -> Result<ActionResult, EngineError> {
        let chord = Chord::parse(key).map_err(|e| script(e.to_string()))?;
        let located = match target {
            Some(t) => Some(self.locate(t).await?),
            None => None,
        };
        let devtools = self.input_devtools().await?;
        if let Some(l) = &located {
            self.aimed_at(l, MarkShape::Box);
            focus(&devtools.at(l.session.clone()), l.backend).await?;
        }
        let watch = self.watch().await?;
        press(&devtools, &chord).await?;
        self.settled(watch).await?;
        self.noted(located.and_then(|l| l.note)).await
    }

    /// Chooses `values` in the select `target`.
    pub(in crate::agent) async fn select(
        &mut self,
        target: &NodeRef,
        values: &[String],
    ) -> Result<ActionResult, EngineError> {
        if values.is_empty() {
            return Err(script("selectOption needs at least one value"));
        }
        let located = self.locate(target).await?;
        self.aimed_at(&located, MarkShape::Box);
        let devtools = self.input_devtools().await?.at(located.session.clone());
        let mut watch = self.watch().await?;
        watch.quick();
        let note = self.choose(&devtools, &located, values).await?;
        self.settled(watch).await?;
        self.noted(join([located.note, note])).await
    }

    /// Chooses `target` when it is an option of a dropdown `<select>`, for a click that
    /// could not reach it, and returns its note. `None` for any other node.
    pub(in crate::agent) async fn click_option(
        &mut self,
        target: &NodeRef,
    ) -> Result<Option<Option<String>>, EngineError> {
        let located = self.locate(target).await?;
        let devtools = self.input_devtools().await?.at(located.session.clone());
        let object = resolve(&devtools, located.backend).await?;
        let mut watch = self.watch().await?;
        watch.quick();
        let chosen = call_on(&devtools, select::click_option(&object)).await?;
        match Selected::read(&chosen) {
            Selected::NotSelect => Ok(None),
            Selected::Refused(why) => Err(script(why)),
            Selected::Done(_) => {
                self.settled(watch).await?;
                Ok(Some(located.note))
            }
        }
    }

    /// Chooses `values` in a native `<select>`, or drives a custom one with clicks and
    /// keys. Returns a note when the result needs one.
    pub(super) async fn choose(
        &mut self,
        devtools: &DevTools,
        located: &crate::agent::snapshot::refs::Located,
        values: &[String],
    ) -> Result<Option<String>, EngineError> {
        let object = resolve(devtools, located.backend).await?;
        let chosen = call_on(devtools, select::select(&object, values)).await?;
        match Selected::read(&chosen) {
            Selected::Done(_) => Ok(None),
            Selected::Refused(why) => Err(script(why)),
            Selected::NotSelect => self.choose_custom(devtools, located, values).await,
        }
    }

    /// Sets the files of the file input `target`. The broker has checked the paths.
    pub(in crate::agent) async fn upload(
        &mut self,
        target: &NodeRef,
        paths: &[PathBuf],
    ) -> Result<ActionResult, EngineError> {
        let located = self.locate(target).await?;
        self.aimed_at(&located, MarkShape::Box);
        let devtools = self.frame_devtools(&located).await?;
        let files: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        let mut watch = self.watch().await?;
        watch.quick();
        let params = json!({ "files": files, "backendNodeId": located.backend });
        devtools
            .call("DOM.setFileInputFiles", params)
            .await
            .map_err(|_| {
                script(format!(
                    "{target} is not a file input. Pass the ref of the file chooser itself"
                ))
            })?;
        self.settled(watch).await?;
        self.noted(located.note).await
    }
}
