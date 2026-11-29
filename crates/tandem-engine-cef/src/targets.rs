//! Out-of-process frames: the DevTools sessions a page attaches to its cross-site
//! frames. Pure, so it is tested without CEF.
//!
//! Chromium runs a cross-site frame in its own renderer process. The page's own
//! session cannot read or touch it. `Target.setAutoAttach` with `flatten` attaches each
//! such frame as a child session on the same connection, and the events below say
//! which. [`Targets`] keeps them, so a call about a node in that frame goes to its
//! session. A frame inside an out-of-process frame attaches under that frame's
//! session, so the parents form a tree whose root is the page.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use serde_json::{Value, json};

use crate::cdp::Event;

/// One out-of-process frame and its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FrameTarget {
    /// The child session's ID, which calls about this frame carry.
    pub(crate) session: String,
    /// The frame's DevTools ID. For a frame target it is also its target ID.
    pub(crate) frame: String,
    /// The session that holds the frame's `iframe` element. `None` for the page.
    pub(crate) parent: Option<String>,
}

/// The out-of-process frames attached to one page, in the order they attached.
#[derive(Debug, Clone, Default)]
pub(crate) struct Targets {
    frames: Vec<FrameTarget>,
}

impl Targets {
    /// Notes an attach or detach. Other events are ignored.
    pub(crate) fn apply(&mut self, event: &Event) {
        let params = &event.params;
        let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned);
        match event.method.as_str() {
            "Target.attachedToTarget" => {
                let info = params.get("targetInfo");
                let kind = text(info.and_then(|i| i.get("type")));
                let (Some(session), Some(frame)) = (
                    text(params.get("sessionId")),
                    text(info.and_then(|i| i.get("targetId"))),
                ) else {
                    return;
                };
                if kind.as_deref() != Some("iframe") {
                    return;
                }
                self.frames
                    .retain(|t| t.session != session && t.frame != frame);
                self.frames.push(FrameTarget {
                    session,
                    frame,
                    parent: event.session.clone(),
                });
            }
            "Target.detachedFromTarget" => {
                if let Some(session) = text(params.get("sessionId")) {
                    self.forget(&session);
                }
            }
            _ => {}
        }
    }

    /// Drops a session and every session attached under it.
    fn forget(&mut self, session: &str) {
        let mut gone = vec![session.to_owned()];
        while let Some(s) = gone.pop() {
            let (under, kept) = std::mem::take(&mut self.frames)
                .into_iter()
                .partition::<Vec<_>, _>(|t| t.session == s || t.parent.as_deref() == Some(&s));
            self.frames = kept;
            gone.extend(
                under
                    .into_iter()
                    .filter(|t| t.session != s)
                    .map(|t| t.session),
            );
        }
    }

    /// Every attached frame, parents before their children.
    pub(crate) fn all(&self) -> Vec<FrameTarget> {
        let mut out: Vec<FrameTarget> = Vec::with_capacity(self.frames.len());
        let mut parents: Vec<Option<String>> = vec![None];
        while let Some(parent) = parents.pop() {
            for t in self.frames.iter().filter(|t| t.parent == parent) {
                out.push(t.clone());
                parents.push(Some(t.session.clone()));
            }
        }
        out
    }

    /// Every session ID, children before their parents, for detaching.
    pub(crate) fn sessions(&self) -> Vec<String> {
        self.all().into_iter().rev().map(|t| t.session).collect()
    }
}

/// The frame target of `session` among `targets`.
pub(crate) fn find<'a>(targets: &'a [FrameTarget], session: &str) -> Option<&'a FrameTarget> {
    targets.iter().find(|t| t.session == session)
}

/// `Target.setAutoAttach` parameters: attach out-of-process frames as flat child
/// sessions, and let them run at once.
pub(crate) fn auto_attach(on: bool) -> Value {
    json!({
        "autoAttach": on,
        "waitForDebuggerOnStart": false,
        "flatten": true,
        "filter": [{ "type": "iframe" }],
    })
}

/// The origin of the content box in a `DOM.getBoxModel` result: where a frame's own
/// viewport starts inside its `iframe` element, in the parent's coordinates.
pub(crate) fn content_origin(reply: &Value) -> Option<(f64, f64)> {
    let quad = reply.pointer("/model/content")?.as_array()?;
    Some((quad.first()?.as_f64()?, quad.get(1)?.as_f64()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(method: &str, params: Value, session: Option<&str>) -> Event {
        Event {
            method: method.to_owned(),
            params,
            session: session.map(str::to_owned),
        }
    }

    fn attached(session: &str, frame: &str, kind: &str, on: Option<&str>) -> Event {
        let params = json!({
            "sessionId": session,
            "targetInfo": { "targetId": frame, "type": kind, "url": "http://b.test/" },
            "waitingForDebugger": false,
        });
        event("Target.attachedToTarget", params, on)
    }

    #[test]
    fn frames_attach_under_the_session_the_event_came_on() {
        let mut targets = Targets::default();
        targets.apply(&attached("S1", "F1", "iframe", None));
        targets.apply(&attached("W1", "W", "worker", None));
        targets.apply(&attached("S2", "F2", "iframe", Some("S1")));
        targets.apply(&event("Page.loadEventFired", json!({}), Some("S1")));
        let all = targets.all();
        assert_eq!(all.len(), 2);
        assert_eq!(
            all[0],
            FrameTarget {
                session: "S1".into(),
                frame: "F1".into(),
                parent: None,
            }
        );
        assert_eq!(all[1].parent.as_deref(), Some("S1"));
        assert_eq!(targets.sessions(), ["S2", "S1"]);
        assert_eq!(find(&all, "S2").map(|t| t.frame.as_str()), Some("F2"));
    }

    #[test]
    fn a_detach_drops_the_frame_and_frames_inside_it() {
        let mut targets = Targets::default();
        targets.apply(&attached("S1", "F1", "iframe", None));
        targets.apply(&attached("S2", "F2", "iframe", Some("S1")));
        targets.apply(&attached("S3", "F3", "iframe", None));
        targets.apply(&event(
            "Target.detachedFromTarget",
            json!({ "sessionId": "S1", "targetId": "F1" }),
            None,
        ));
        let all = targets.all();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].session, "S3");
    }

    #[test]
    fn a_frame_that_attaches_again_keeps_one_entry() {
        let mut targets = Targets::default();
        targets.apply(&attached("S1", "F1", "iframe", None));
        // A cross-site navigation in the frame swaps its process and its session.
        targets.apply(&attached("S9", "F1", "iframe", None));
        assert_eq!(targets.all().len(), 1);
        assert_eq!(targets.all()[0].session, "S9");
    }

    #[test]
    fn the_content_box_gives_the_frame_origin() {
        let reply = json!({ "model": {
            "border": [10, 20, 110, 20, 110, 70, 10, 70],
            "content": [11, 21, 109, 21, 109, 69, 11, 69],
        }});
        assert_eq!(content_origin(&reply), Some((11.0, 21.0)));
        assert_eq!(content_origin(&json!({})), None);
        assert_eq!(auto_attach(false)["autoAttach"], json!(false));
        assert_eq!(auto_attach(true)["flatten"], json!(true));
    }
}
