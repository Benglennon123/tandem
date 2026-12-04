//! Out-of-process frames on CEF: attaching them, and aiming calls and input at them.
//!
//! A cross-site frame runs in its own renderer, which the page's session cannot see
//! into. The first read of a page turns on `Target.setAutoAttach`, and each such frame
//! then attaches as a flat child session (see [`crate::targets`]). Before its first
//! use a session gets the same domains the page has, and auto-attach of its own for
//! the frames inside it.
//!
//! A node's ref says which frame holds it, and the frame says which session to call.
//! Mouse events for a node go to its frame's session too, in the frame's viewport.
//! Key, text and drag input goes to the page. A frame's quads are in its own
//! viewport, so [`AgentPage::frame_offset`] says where that viewport sits in the
//! page's, for checks and marks in the page's viewport.

use serde_json::{Value, json};
use tandem_engine::EngineError;

use super::page::AgentPage;
use super::pointer::geometry::Point;
use super::snapshot::refs::Located;
use crate::embed::devtools::DevTools;
use crate::targets::{self, FrameTarget};

/// What a frame's session needs before it is read or driven: the page's domains, focus
/// emulation for key and text input, and auto-attach for the frames inside it.
fn prepare_calls() -> [(&'static str, Value); 6] {
    [
        ("Target.setAutoAttach", targets::auto_attach(true)),
        ("DOM.enable", Value::Null),
        ("Accessibility.enable", Value::Null),
        ("Page.enable", Value::Null),
        ("Network.enable", crate::cdp::network_enable()),
        (
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": true }),
        ),
    ]
}

fn gone() -> EngineError {
    EngineError::Script("the frame is gone. Take a new snapshot".to_owned())
}

impl AgentPage {
    /// The page's out-of-process frames, parents first, each ready to read and drive.
    /// The first call turns auto-attach on, which attaches the frames there already
    /// before it replies.
    pub(super) async fn frame_targets(&mut self) -> Result<Vec<FrameTarget>, EngineError> {
        let devtools = self.devtools().await?;
        if !self.attach_on {
            devtools
                .call("Target.setAutoAttach", targets::auto_attach(true))
                .await?;
            self.attach_on = true;
        }
        // Preparing a frame can attach the frames inside it, so go until none is new.
        loop {
            let all = devtools.frames();
            let new: Vec<FrameTarget> = all
                .iter()
                .filter(|t| !self.prepared.contains(&t.session))
                .cloned()
                .collect();
            if new.is_empty() {
                return Ok(all);
            }
            for target in new {
                let frame = devtools.at(Some(target.session.clone()));
                for (method, params) in prepare_calls() {
                    if let Err(error) = frame.call(method, params).await {
                        tracing::debug!(%error, method, "frame session not prepared");
                    }
                }
                tracing::debug!(session = %target.session, "frame session ready");
                self.prepared.insert(target.session);
            }
        }
    }

    /// DevTools for the frame that holds a located node.
    pub(crate) async fn frame_devtools(
        &mut self,
        located: &Located,
    ) -> Result<DevTools, EngineError> {
        Ok(self.devtools().await?.at(located.session.clone()))
    }

    /// Where the viewport of the frame behind `session` starts, in the page's
    /// viewport. The page's own is at the origin. Each step out adds the content box
    /// of the `iframe` element that holds the frame, as its parent sees it.
    pub(crate) async fn frame_offset(
        &mut self,
        session: Option<&str>,
    ) -> Result<Point, EngineError> {
        let Some(session) = session else {
            return Ok(Point::ORIGIN);
        };
        let devtools = self.devtools().await?;
        let all = devtools.frames();
        let mut offset = Point::ORIGIN;
        let mut at = Some(session.to_owned());
        while let Some(s) = at {
            let target = targets::find(&all, &s).ok_or_else(gone)?;
            let parent = devtools.at(target.parent.clone());
            let owner = parent
                .call("DOM.getFrameOwner", json!({ "frameId": target.frame }))
                .await
                .map_err(|_| gone())?;
            let owner = owner
                .get("backendNodeId")
                .and_then(Value::as_i64)
                .ok_or_else(gone)?;
            let model = parent
                .call("DOM.getBoxModel", json!({ "backendNodeId": owner }))
                .await
                .map_err(|_| gone())?;
            let (x, y) = targets::content_origin(&model).ok_or_else(gone)?;
            offset = offset.plus(Point { x, y });
            at = target.parent.clone();
        }
        Ok(offset)
    }
}
