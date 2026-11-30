//! Frames for the human's replay: a picture of the tab after each action that worked.
//!
//! The broker decides when a frame is taken and hands it to the [`FrameHook`]. It
//! keeps none, and nothing an agent can call returns one. The frame is taken after the
//! action's result went back to the agent, while the broker still holds the page, so
//! the agent never waits for it and frames arrive in step order. See ADR 0034.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use tandem_core::TabId;
use tandem_core::trail::Frame;
use tandem_engine::{EngineError, Page};
use tokio::sync::OwnedMutexGuard;

use crate::Broker;

/// Hears each frame taken in a tab, after the step it shows went to the
/// [`crate::TrailHook`]. Post the work elsewhere, as the shell does to the chrome.
pub type FrameHook = Arc<dyn Fn(TabId, Frame) + Send + Sync>;

/// Where frames go, and whether to take them.
pub(crate) struct Frames {
    hook: FrameHook,
    on: Arc<AtomicBool>,
}

impl Broker {
    /// Takes a frame after each action that worked, while `on` is true, and sends it
    /// to `hook`. See [`FrameHook`].
    #[must_use]
    pub fn with_frames(mut self, hook: FrameHook, on: Arc<AtomicBool>) -> Self {
        self.frames = Some(Frames { hook, on });
        self
    }

    /// Takes a frame of `tab` in the background, holding its page until the frame is
    /// out, so the next action waits for it.
    pub(crate) fn take_frame(&self, tab: TabId, mut page: OwnedMutexGuard<Box<dyn Page>>) {
        let Some(frames) = &self.frames else { return };
        if !frames.on.load(Ordering::Relaxed) {
            return;
        }
        let hook = Arc::clone(&frames.hook);
        tokio::spawn(async move {
            let started = Instant::now();
            match page.frame().await {
                Ok(frame) => {
                    tracing::debug!(%tab, ms = started.elapsed().as_millis(), "frame taken");
                    // Still holding the page, so the next step cannot overtake it.
                    hook(tab, frame);
                }
                Err(EngineError::Unsupported { .. }) => {}
                Err(error) => tracing::debug!(%tab, %error, "no frame"),
            }
            drop(page);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tandem_core::{Action, AgentId, SnapshotOptions};

    use super::*;
    use crate::test_engine::Recorder;

    type Seen = Arc<Mutex<Vec<String>>>;

    fn broker(on: bool) -> (Broker, Seen, Arc<AtomicBool>) {
        let seen = Seen::default();
        let switch = Arc::new(AtomicBool::new(on));
        let trail = {
            let seen = Arc::clone(&seen);
            Arc::new(move |_, step| seen.lock().unwrap().push(format!("{step:?}")))
        };
        let frames: FrameHook = {
            let seen = Arc::clone(&seen);
            Arc::new(move |_, _| seen.lock().unwrap().push("frame".to_owned()))
        };
        let b = Broker::new()
            .with_backend(Arc::new(Recorder::default()))
            .with_trail_hook(trail)
            .with_frames(frames, Arc::clone(&switch));
        (b, seen, switch)
    }

    fn click(target: &str) -> Action {
        serde_json::from_value(serde_json::json!({ "kind": "click", "ref": target })).unwrap()
    }

    #[tokio::test]
    async fn each_action_that_worked_gets_a_frame_after_its_step() {
        let (b, seen, switch) = broker(true);
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(agent).await.unwrap();
        b.act(agent, tab, click("e1")).await.unwrap();
        // The next action waits for the frame, so it lands before the next step.
        b.act(agent, tab, click("e2")).await.unwrap();
        b.snapshot(agent, tab, SnapshotOptions::default())
            .await
            .unwrap();
        assert!(b.act(other, tab, click("e3")).await.is_err());
        // A popup that closed itself has nothing to show.
        b.act(agent, tab, click("closes")).await.unwrap();
        switch.store(false, Ordering::Relaxed);
        b.act(agent, tab, click("e4")).await.unwrap();
        b.snapshot(agent, tab, SnapshotOptions::default())
            .await
            .unwrap();
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            [
                "Clicked { target: None }",
                "frame",
                "Clicked { target: None }",
                "frame",
                "Read",
                "Clicked { target: None }",
                "Clicked { target: None }",
                "Read",
            ]
        );
    }

    #[tokio::test]
    async fn no_frames_without_a_hook() {
        let engine = Recorder::default();
        let calls = engine.calls();
        let b = Broker::new().with_backend(Arc::new(engine));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.act(agent, tab, click("e1")).await.unwrap();
        b.act(agent, tab, click("e2")).await.unwrap();
        assert!(!calls.lock().unwrap().iter().any(|c| c == "frame"));
    }
}
