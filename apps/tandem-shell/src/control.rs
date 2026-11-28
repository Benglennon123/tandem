//! Reports the human's control changes on agent tabs to the broker.
//!
//! The chrome raises a change when the human clicks or types in an agent's page, or
//! presses the control pill. The broker lives on the MCP thread and is built after the
//! window opens, so the reporter holds it in a slot that fills once it exists.
//!
//! Agent tabs in the chrome use the broker's tab IDs. A tab the broker does not know
//! is logged and skipped.

use std::sync::{Arc, OnceLock};

use tandem_broker::{Broker, BrokerError};
use tandem_core::{Control, TabId};

/// Shared handle the chrome uses to report takeover and hand back. Cheap to clone.
#[derive(Clone, Default)]
pub(crate) struct ControlReporter {
    broker: Arc<OnceLock<Arc<Broker>>>,
}

impl ControlReporter {
    /// Connects the reporter to the broker once it is running.
    pub(crate) fn attach(&self, broker: Arc<Broker>) {
        if self.broker.set(broker).is_err() {
            tracing::warn!("control reporter already has a broker");
        }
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
            Control::Human => broker
                .last_tool_call(tab)
                .map(|call| tandem_telemetry::LastTool {
                    tool: call.tool,
                    ago_ms: u64::try_from(call.ago.as_millis()).unwrap_or(u64::MAX),
                }),
            _ => None,
        };
        let result = match control {
            Control::Human => broker.human_takeover(tab),
            Control::Agent => broker.hand_back(tab),
            // Only the agent asks for the human. The chrome never sets this.
            Control::AwaitingHuman { .. } => return,
        };
        match result {
            Ok(()) => {
                tracing::info!(%tab, ?control, "control change reported to broker");
                let to = match control {
                    Control::Agent => tandem_telemetry::Actor::Agent,
                    _ => tandem_telemetry::Actor::Human,
                };
                tandem_telemetry::record(tandem_telemetry::Event::ControlChanged { to, last_tool });
            }
            Err(BrokerError::UnknownTab(_)) => {
                tracing::debug!(%tab, "tab is not a broker tab. control change stays local");
            }
            Err(error) => tracing::warn!(%tab, %error, "broker refused control change"),
        }
    }
}
