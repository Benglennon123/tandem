//! Reports the human's control changes on agent tabs to the broker.
//!
//! The chrome raises a change when the human clicks or types in an agent's page, or
//! presses the control pill. The broker lives on the MCP thread and is built after the
//! window opens, so the reporter holds it in a slot that fills once it exists.
//!
//! Agent tabs in the chrome use the broker's tab IDs. A tab the broker does not know
//! is logged and skipped. The human's answers to approvals go the same way.

use std::sync::{Arc, OnceLock};

use tandem_broker::{Broker, BrokerError};
use tandem_core::{AgentId, Answer, Control, TabId};

/// Shared handle the chrome uses to report takeover and hand back. Cheap to clone.
#[derive(Clone, Default)]
pub(crate) struct ControlReporter {
    broker: Arc<OnceLock<Arc<Broker>>>,
    /// The broker's runtime, where an allowed action runs.
    runtime: Arc<OnceLock<tokio::runtime::Handle>>,
}

impl ControlReporter {
    /// Connects the reporter to the broker once it is running. Call on the broker's
    /// runtime.
    pub(crate) fn attach(&self, broker: Arc<Broker>) {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let _ = self.runtime.set(handle);
        }
        if self.broker.set(broker).is_err() {
            tracing::warn!("control reporter already has a broker");
        }
    }

    /// Passes the human's answer to an approval, from the agent panel or the card,
    /// to the broker. An allowed
    /// action runs on the broker's runtime, never on the main thread.
    pub(crate) fn answer(&self, tab: TabId, answer: Answer) {
        let (Some(broker), Some(runtime)) = (self.broker.get(), self.runtime.get()) else {
            tracing::warn!(%tab, "broker not running. approval not passed on");
            return;
        };
        let broker = Arc::clone(broker);
        runtime.spawn(async move {
            if let Err(error) = broker.answer(tab, answer).await {
                tracing::warn!(%tab, %error, "broker refused the approval answer");
            }
        });
    }

    /// The human pauses `agent` in every tab, from the agents page.
    pub(crate) fn pause_agent(&self, agent: AgentId) {
        self.on_broker(move |broker| broker.pause_agent(agent));
    }

    /// The human lets a paused agent carry on.
    pub(crate) fn resume_agent(&self, agent: AgentId) {
        self.on_broker(move |broker| broker.resume_agent(agent));
    }

    /// The human stops `agent`. Its tabs are let go on the broker's runtime, never
    /// on the main thread.
    pub(crate) fn stop_agent(&self, agent: AgentId) {
        self.on_broker(move |broker| broker.stop_agent(agent));
    }

    /// Runs `f` on the broker's runtime.
    fn on_broker(&self, f: impl FnOnce(&Broker) + Send + 'static) {
        let (Some(broker), Some(runtime)) = (self.broker.get(), self.runtime.get()) else {
            tracing::warn!("broker not running. the agents page did nothing");
            return;
        };
        let broker = Arc::clone(broker);
        runtime.spawn(async move { f(&broker) });
    }

    /// Tells the broker who now controls `tab`. Agent calls return `Paused` until the
    /// human hands back.
    pub(crate) fn report(&self, tab: TabId, control: &Control) {
        let Some(broker) = self.broker.get() else {
            tracing::warn!(%tab, "broker not running. control change not reported");
            return;
        };
        // Read before the takeover, so the event says what the agent last tried.
        let last_tool = match control {
            Control::Human | Control::Kept => {
                broker
                    .last_tool_call(tab)
                    .map(|call| tandem_telemetry::LastTool {
                        tool: call.tool,
                        ago_ms: u64::try_from(call.ago.as_millis()).unwrap_or(u64::MAX),
                    })
            }
            _ => None,
        };
        // Read before the hand back, which ends the agent's request for the human.
        let waited = match control {
            Control::Agent => broker.human_request_age(tab),
            _ => None,
        };
        let result = match control {
            Control::Human => broker.human_takeover(tab),
            Control::Kept => broker.human_keep(tab),
            Control::Agent => broker.hand_back(tab),
            // Only the agent or the broker sets these. The chrome never does.
            Control::AwaitingHuman { .. } | Control::AwaitingApproval { .. } => return,
        };
        match result {
            Ok(()) => {
                tracing::info!(%tab, ?control, "control change reported to broker");
                if matches!(control, Control::Human | Control::Kept)
                    && let Some(runtime) = self.runtime.get()
                {
                    let broker = Arc::clone(broker);
                    runtime.spawn(async move { broker.shed_scripts(tab).await });
                }
                let to = match control {
                    Control::Agent => tandem_telemetry::Actor::Agent,
                    _ => tandem_telemetry::Actor::Human,
                };
                tandem_telemetry::record(tandem_telemetry::Event::ControlChanged { to, last_tool });
                if let Some(waited) = waited {
                    tandem_telemetry::record(tandem_telemetry::Event::HumanRequestResolved {
                        by: tandem_telemetry::Actor::Human,
                        wait_ms: u64::try_from(waited.as_millis()).unwrap_or(u64::MAX),
                    });
                }
            }
            Err(BrokerError::UnknownTab(_)) => {
                tracing::debug!(%tab, "tab is not a broker tab. control change stays local");
            }
            Err(error) => tracing::warn!(%tab, %error, "broker refused control change"),
        }
    }
}
