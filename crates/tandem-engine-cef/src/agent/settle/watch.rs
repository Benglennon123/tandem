//! Waiting for an agent's page to settle after an action, through DevTools.
//!
//! [`AgentPage::watch`] starts listening before the action's input goes out, and
//! [`AgentPage::settled`] waits afterwards. Between events it samples the layout
//! every [`SAMPLE`], since Chromium sends no event when layout changes.

use std::time::{Duration, Instant};

use serde_json::Value;
use tandem_engine::EngineError;
use tokio::sync::broadcast::{self, error::RecvError, error::TryRecvError};

use super::{Poll, Settle, layout_sample};
use crate::agent::AgentPage;
use crate::embed::devtools::{DevTools, Event};

/// How often the layout is sampled while waiting.
const SAMPLE: Duration = Duration::from_millis(50);

/// A settle in progress, from just before an action's input.
#[derive(Debug)]
pub(crate) struct Watch {
    events: broadcast::Receiver<Event>,
    settle: Settle,
}

async fn sample(devtools: &DevTools) -> Option<(u64, u64)> {
    let reply = devtools.call("Performance.getMetrics", Value::Null).await;
    reply.ok().as_ref().and_then(layout_sample)
}

impl AgentPage {
    /// Starts watching the page. Call it before sending an action's input.
    pub(crate) async fn watch(&mut self) -> Result<Watch, EngineError> {
        let devtools = self.devtools().await?;
        if !self.settle_on {
            devtools.call("Network.enable", Value::Null).await?;
            devtools.call("Performance.enable", Value::Null).await?;
            self.settle_on = true;
        }
        let events = devtools.events()?;
        let mut settle = Settle::new(Instant::now());
        if let Some(s) = sample(&devtools).await {
            settle.layout(s, Instant::now());
        }
        Ok(Watch { events, settle })
    }

    /// Waits until the page has settled after the input, or the cap runs out. A
    /// capped wait is no error: the result shows the page as it is.
    pub(crate) async fn settled(&mut self, watch: Watch) -> Result<(), EngineError> {
        let devtools = self.devtools().await?;
        let Watch {
            mut events,
            mut settle,
        } = watch;
        settle.changed(Instant::now());
        loop {
            loop {
                match events.try_recv() {
                    Ok(e) => settle.feed(&e.method, &e.params, Instant::now()),
                    Err(TryRecvError::Lagged(_)) => settle.changed(Instant::now()),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Closed) => return Err(EngineError::Closed),
                }
            }
            if let Some(s) = sample(&devtools).await {
                settle.layout(s, Instant::now());
            }
            let wait = match settle.poll(Instant::now()) {
                Poll::Settled => return Ok(()),
                Poll::Capped => {
                    tracing::debug!("page still busy at the settle cap");
                    return Ok(());
                }
                Poll::Wait(wait) => wait.min(SAMPLE),
            };
            match tokio::time::timeout(wait, events.recv()).await {
                Ok(Ok(e)) => settle.feed(&e.method, &e.params, Instant::now()),
                Ok(Err(RecvError::Lagged(_))) => settle.changed(Instant::now()),
                Ok(Err(RecvError::Closed)) => return Err(EngineError::Closed),
                Err(_) => {}
            }
        }
    }
}
