//! The load-ahead predictor in the chrome, behind `TANDEM_PREDICT_AHEAD=1`.
//!
//! One [`Live`] model serves every window that shares a history store. It is
//! built on a worker thread from the human's visits at launch, takes each new
//! visit as it commits, and starts again when history is cleared. The command
//! bar then asks the blend how sure it is of its top match, in place of ADR
//! 0054's visits and frecency rule. See `crate::model::predict`.

use std::sync::{Mutex, PoisonError, Weak as StdWeak};
use std::time::{Instant, SystemTime};

use tandem_core::flags;
use tandem_history::HistoryStore;

use super::*;
use crate::model::predict::live::VISITS_KEPT;
use crate::model::predict::{Blend, Context, Learned, Live};

/// The model for the store windows share, and the store it was built from.
static SHARED: Mutex<Option<(StdWeak<HistoryStore>, Arc<Live>)>> = Mutex::new(None);

/// The shared model for `store`, starting its load if it is new.
fn live_for(store: &Arc<HistoryStore>) -> Arc<Live> {
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((built_from, live)) = shared.as_ref()
        && built_from.upgrade().is_some_and(|s| Arc::ptr_eq(&s, store))
    {
        return Arc::clone(live);
    }
    let live = Arc::new(Live::default());
    *shared = Some((Arc::downgrade(store), Arc::clone(&live)));
    load(&live, store);
    live
}

/// Reads the human's visits on a worker and installs the model built from them.
fn load(live: &Arc<Live>, store: &Arc<HistoryStore>) {
    let generation = live.generation();
    let (live, store) = (Arc::clone(live), Arc::clone(store));
    let spawned = std::thread::Builder::new()
        .name("tandem-predict-load".into())
        .spawn(move || {
            let start = Instant::now();
            let visits = match store.human_visits() {
                Ok(v) => v,
                Err(error) => {
                    tracing::warn!(%error, "could not read history for the predictor");
                    return;
                }
            };
            let recent = &visits[visits.len().saturating_sub(VISITS_KEPT)..];
            let learned = Learned::from_visits(recent.iter().map(|v| (v.url.as_str(), v.at)));
            let pages = learned.pages().len();
            live.install(learned, generation);
            tracing::info!(
                visits = recent.len(),
                pages,
                ms = start.elapsed().as_millis(),
                "load-ahead predictor ready"
            );
        });
    if let Err(error) = spawned {
        tracing::error!(%error, "could not start the predictor's load");
    }
}

impl State {
    /// Starts the predictor for `store` when `TANDEM_PREDICT_AHEAD` is on.
    pub(super) fn predict_attach(&mut self, store: &Arc<HistoryStore>) {
        if flags::PREDICT_AHEAD.is_on() {
            tracing::info!("the load-ahead predictor decides the command bar's loads");
            self.ahead.set_predict(Some(live_for(store)));
        }
    }

    /// A visit by the human was recorded.
    pub(super) fn predict_visit(&self, url: &str) {
        if let Some(live) = self.ahead.predict() {
            live.observe(url, SystemTime::now());
        }
    }

    /// History was cleared: the model forgets it too and loads again.
    pub(super) fn predict_cleared(&self) {
        if let (Some(live), Some(history)) = (self.ahead.predict(), &self.history) {
            live.clear();
            load(live, history.store());
        }
    }

    /// The blend's confidence, from 0 to 1, that the human opens `url` next from
    /// the page they are on: after typing `typed` in the command bar, or with
    /// `None`, from what they opened after this page before. The hook for any
    /// load ahead, such as a link under the pointer. `None` while the model
    /// loads or when the predictor is off, so the caller's own rule decides.
    pub(super) fn predict_confidence(&self, typed: Option<&str>, url: &str) -> Option<f32> {
        let live = self.ahead.predict()?;
        let current = self.browser.active_tab().map(|t| t.url.as_str());
        live.with(|learned| {
            let ctx = Context {
                current,
                typed,
                hovered: None,
                now: SystemTime::now(),
                learned,
            };
            Blend::default().confidence(&ctx, url)
        })
    }
}
