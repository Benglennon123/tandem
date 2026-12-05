//! Keeping an agent page's [`Inflight`] up to date, from a receiver of its DevTools
//! events kept for the page's life. Events wait in the receiver until the page next
//! asks, so nothing runs in the background.

use std::time::Instant;

use tandem_engine::EngineError;
use tokio::sync::broadcast::{self, error::TryRecvError};

use super::{Inflight, Network};
use crate::agent::AgentPage;
use crate::embed::devtools::Event;

/// An agent page's requests in flight, and the events not yet fed in.
#[derive(Debug)]
pub(crate) struct Tracked {
    events: broadcast::Receiver<Event>,
    inflight: Inflight,
}

impl AgentPage {
    /// Turns `Network` events on and starts tracking requests, once per page.
    /// `loading` says a new document is about to load, so no request of the page
    /// can have started unseen.
    pub(crate) async fn track_network(&mut self, loading: bool) -> Result<(), EngineError> {
        if self.network.is_some() {
            return Ok(());
        }
        let devtools = self.devtools().await?;
        let events = devtools.events()?;
        devtools
            .call("Network.enable", crate::cdp::network_enable())
            .await?;
        let now = Instant::now();
        let inflight = if loading {
            Inflight::from_load(now)
        } else {
            Inflight::new(now)
        };
        self.network = Some(Tracked { events, inflight });
        Ok(())
    }

    /// What the page's network is doing now, with every event so far fed in.
    pub(crate) async fn network(&mut self) -> Network {
        if self.track_network(false).await.is_err() {
            return Network::Unknown;
        }
        let Some(tracked) = self.network.as_mut() else {
            return Network::Unknown;
        };
        loop {
            match tracked.events.try_recv() {
                // Out-of-process frames load their own requests. The page's are enough
                // to say whether it is still loading.
                Ok(e) if e.session.is_none() => {
                    tracked.inflight.feed(&e.method, &e.params, Instant::now());
                }
                Ok(_) => {}
                Err(TryRecvError::Lagged(_)) => tracked.inflight.lagged(Instant::now()),
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
        tracked.inflight.state(Instant::now())
    }
}
