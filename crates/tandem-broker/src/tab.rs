//! Tab bookkeeping.

use std::time::Instant;

use serde::Serialize;
use tandem_core::action::Download;
use tandem_core::{AgentId, Control, NodeRef, OpenDialog, TabId};
use url::Url;

use crate::BrokerError;

/// Broker-side record of a tab.
#[derive(Debug, Clone)]
pub(crate) struct TabEntry {
    pub(crate) owner: AgentId,
    pub(crate) control: Control,
    /// Last URL the tab loaded or was asked to load.
    pub(crate) url: Option<Url>,
    /// Prompts on the page waiting for the human, such as a JavaScript dialog.
    pub(crate) page_holds: u32,
    /// The page, not the agent or the human, moved the tab to `AwaitingHuman`.
    pub(crate) paused_by_page: bool,
    /// The owner's last tool call on this tab, and when it began.
    pub(crate) last_call: Option<(String, Instant)>,
    /// When the agent last asked for the human here, until the tab is handed back.
    pub(crate) asked_at: Option<Instant>,
    /// The tab whose page opened this one, such as a popup's.
    pub(crate) opener: Option<TabId>,
    /// Tabs this page opened that no action result has named yet.
    pub(crate) new_tabs: Vec<TabId>,
    /// Downloads this page started that no action result has named yet.
    pub(crate) downloads: Vec<Download>,
    /// The agent took this tab from the human. Letting go gives it back, never closes it.
    pub(crate) taken: bool,
    /// What each ref the agent was shown named, for the trail.
    pub(crate) refs: crate::trail::Refs,
    /// The last page the trail reported, fragment aside.
    pub(crate) trail_page: Option<Url>,
    /// The field the agent last clicked or typed in, where Enter lands.
    pub(crate) focused: Option<NodeRef>,
    /// What lies under the point of the click about to run, for the trail.
    pub(crate) point: Option<((u32, u32), tandem_core::trail::Target)>,
    /// The JavaScript dialog the last action left open.
    pub(crate) dialog: Option<OpenDialog>,
    /// What waits for the human's approval, while the tab is `AwaitingApproval`.
    pub(crate) held: Option<crate::guard::Held>,
    /// What the human chose about the last approval, or what the page asked the
    /// human for, for the agent's next result.
    pub(crate) outcome: Option<String>,
    /// How many times the agent gained control since the page was last cleared. Above
    /// zero the page may hold a password the human filled, and its password fields are
    /// cleared before the agent's next call.
    pub(crate) scrub: u32,
    /// The agent ran a script or tried a tailor in this tab, which may still run there.
    pub(crate) scripted: bool,
    /// Tells the page whether the human has the tab. Follows `control`.
    pub(crate) hold: tandem_engine::HumanHold,
}

impl TabEntry {
    pub(crate) fn new(owner: AgentId) -> Self {
        Self {
            owner,
            control: Control::Agent,
            url: None,
            page_holds: 0,
            paused_by_page: false,
            last_call: None,
            asked_at: None,
            opener: None,
            new_tabs: Vec::new(),
            downloads: Vec::new(),
            taken: false,
            refs: crate::trail::Refs::default(),
            trail_page: None,
            focused: None,
            point: None,
            dialog: None,
            held: None,
            outcome: None,
            scrub: 0,
            scripted: false,
            hold: tandem_engine::HumanHold::default(),
        }
    }

    /// Whether the human has the tab: they took it, or the agent asked for them. Not
    /// while they only answer a prompt of the page or an approval.
    pub(crate) fn human_holds(&self) -> bool {
        match self.control {
            Control::Human | Control::Kept => true,
            Control::AwaitingHuman { .. } => !self.paused_by_page,
            Control::Agent | Control::AwaitingApproval { .. } => false,
        }
    }

    pub(crate) fn check_owner(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        if self.owner != agent {
            return Err(BrokerError::NotOwner {
                tab,
                owner: self.owner,
                agent,
            });
        }
        Ok(())
    }

    pub(crate) fn authorize(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        self.check_owner(agent, tab)?;
        if !self.control.agent_may_act() {
            return Err(BrokerError::Paused { tab });
        }
        Ok(())
    }

    pub(crate) fn info(&self, id: TabId) -> TabInfo {
        TabInfo {
            id,
            owner: self.owner,
            control: self.control.clone(),
            url: self.url.clone(),
            opener: self.opener,
            taken: self.taken,
            note: self.outcome.clone(),
            site_rules: None,
        }
    }
}

/// Public view of a tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct TabInfo {
    /// Tab ID.
    pub id: TabId,
    /// Owning agent.
    pub owner: AgentId,
    /// Who has control. The agent may act only when this is `agent`.
    pub control: Control,
    /// Last URL the tab loaded or was asked to load, if any.
    pub url: Option<Url>,
    /// The tab whose page opened this one, such as a popup's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opener: Option<TabId>,
    /// The tab is the human's, taken with `take_tab`. `release_tab` gives it back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub taken: bool,
    /// What the human chose about the last approval, until the next action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Rules for the tab's site, with agent authors credited.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_rules: Option<String>,
}
