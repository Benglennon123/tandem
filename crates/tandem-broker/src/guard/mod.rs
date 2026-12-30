//! The stop before an agent does what cannot be undone.
//!
//! - **Commits.** An action [`commit::commit`] judges final, such as clicking "Send",
//!   is held, not run. A click at a point is judged by the control the engine finds
//!   under it, through a snapshot with `at` set. The tab moves to [`Control::AwaitingApproval`] and the agent gets
//!   [`BrokerError::NeedsApproval`]. Once the human allows it, the broker runs the
//!   held action itself, so the agent cannot swap in another. "Allow on this site"
//!   lets the agent's commits on that site through until it disconnects, but never a
//!   payment.
//! - **Page JavaScript.** A script that only reads runs without asking, see
//!   [`reading`]. One that fetches or waits is refused with how to read pages instead,
//!   and the human is not asked. Any other asks once per site: once, always, or never.
//!   Always and never are kept in the profile's site permissions.
//!
//! Either way, the next action result, and the tab list, say what the human chose.

pub(crate) mod commit;
pub(crate) mod reading;
pub(crate) mod wait;

use std::collections::HashSet;

use tandem_core::trail::Target;
use tandem_core::{
    Action, AgentId, Answer, Ask, AskKind, Control, Decision, Evaluate, LogEntry, SitePermission,
    SnapshotOptions, TabId,
};
use tandem_session::{SitePermissions, origin_of};
use url::Url;

use crate::{Broker, BrokerError, State, control::notify, tab::TabEntry};

/// What the broker holds for the human to approve.
#[derive(Debug, Clone)]
pub(crate) struct Held {
    /// The agent that asked.
    pub(crate) agent: AgentId,
    /// The action to run once allowed. `None` for a script, which the agent runs again.
    pub(crate) action: Option<Action>,
}

/// The sites where the human allowed something, by agent and origin.
#[derive(Debug, Default)]
pub(crate) struct Allowed {
    /// Commits allowed on the site until the agent disconnects.
    pub(crate) commits: HashSet<(AgentId, String)>,
    /// One script allowed on the site, used by the agent's next `evaluate`.
    script_once: HashSet<(AgentId, String)>,
}

impl Allowed {
    /// Drops everything the human allowed `agent`, as when it disconnects.
    pub(crate) fn forget(&mut self, agent: AgentId) {
        self.commits.retain(|(a, _)| *a != agent);
        self.script_once.retain(|(a, _)| *a != agent);
    }
}

/// The origin approvals are kept under, such as `https://mail.example`.
fn origin(url: Option<&Url>) -> String {
    url.and_then(|u| origin_of(u.as_str()))
        .unwrap_or_else(|| "null".to_owned())
}

/// How a site is named to the human, such as `mail.example`.
fn host(url: Option<&Url>) -> String {
    url.and_then(Url::host_str)
        .filter(|h| !h.is_empty())
        .map_or_else(|| "this page".to_owned(), str::to_owned)
}

impl Broker {
    /// Turns approvals on or off. On by default. Off only for test runs on fixture
    /// sites, never for the human's own browsing.
    #[must_use]
    pub fn with_approvals(mut self, on: bool) -> Self {
        self.approvals = on;
        self
    }

    /// Keeps the human's always and never answers for page JavaScript in `sites`.
    /// In memory by default.
    #[must_use]
    pub fn with_site_permissions(mut self, sites: std::sync::Arc<SitePermissions>) -> Self {
        self.sites = sites;
        self
    }

    /// Holds `action` for the human when it cannot be undone and the human has not
    /// allowed such actions on the site.
    ///
    /// # Errors
    /// [`BrokerError::NeedsApproval`] when it holds it.
    pub(crate) async fn hold_commit(
        &self,
        agent: AgentId,
        tab: TabId,
        action: &Action,
    ) -> Result<(), BrokerError> {
        if !self.approvals {
            return Ok(());
        }
        let at_point = match action {
            Action::ClickAt { x, y, .. } => self.under_point(tab, *x, *y).await,
            _ => None,
        };
        let mut state = self.state();
        let State { tabs, allowed, .. } = &mut *state;
        let Some(entry) = tabs.get_mut(&tab) else {
            return Ok(());
        };
        // Naming what is under the point waits for the page. The human may have taken
        // the tab meanwhile, and holding the action would take it back from them.
        entry.authorize(agent, tab)?;
        entry.point = match action {
            Action::ClickAt { x, y, .. } => at_point.clone().map(|t| ((*x, *y), t)),
            _ => None,
        };
        let seen = commit::Seen {
            refs: &entry.refs,
            focused: entry.focused.as_ref(),
            dialog: entry.dialog.as_ref(),
            at_point: at_point.as_ref(),
        };
        let Some(found) = commit::commit(action, seen) else {
            return Ok(());
        };
        let key = (agent, origin(entry.url.as_ref()));
        if !found.payment && allowed.commits.contains(&key) {
            tracing::info!(%agent, %tab, "commit allowed on this site");
            return Ok(());
        }
        let ask = Ask {
            kind: AskKind::Commit,
            what: found.what,
            site: host(entry.url.as_ref()),
            payment: found.payment,
        };
        hold(entry, agent, Some(action.clone()), ask.clone());
        notify(&state, tab);
        drop(state);
        tracing::info!(%agent, %tab, payment = ask.payment, "commit held for the human");
        Err(BrokerError::NeedsApproval {
            tab,
            what: ask.what,
        })
    }

    /// The control a click at `x`, `y` would press, as the engine names it. `None`
    /// when nothing is named there, or the engine cannot tell.
    async fn under_point(&self, tab: TabId, x: u32, y: u32) -> Option<Target> {
        let page = self.page(tab).ok()?;
        let options = SnapshotOptions {
            at: Some((x, y)),
            ..SnapshotOptions::default()
        };
        let found = page.lock().await.snapshot(options).await;
        match found {
            Ok(snapshot) => snapshot
                .nodes
                .first()
                .map(|n| Target::new(&n.role, n.name.trim())),
            Err(error) => {
                tracing::debug!(%tab, %error, "could not name what is under the point");
                None
            }
        }
    }

    /// The site's name when the human chose "Don't allow" for scripts on the tab's
    /// site, whether approvals are on or not.
    pub(crate) fn scripts_denied(&self, tab: TabId) -> Option<String> {
        let url = self.state().tabs.get(&tab)?.url.clone();
        let origin = origin(url.as_ref());
        let denied = self.sites.get(&origin, SitePermission::AgentScripts) == Some(Decision::Deny);
        denied.then(|| host(url.as_ref()))
    }

    /// Whether the human has yet to say if agents may run JavaScript on the tab's site,
    /// so a script that only reads is worth trying before asking.
    pub(crate) fn scripts_undecided(&self, tab: TabId) -> bool {
        self.approvals
            && self
                .sites
                .get(&self.tab_origin(tab), SitePermission::AgentScripts)
                .is_none()
    }

    /// Checks that the human lets agents run JavaScript on the tab's site, and asks
    /// the first time. `evaluate` is the script when it is for `evaluate`, and `None`
    /// for a tailor's, which may well fetch or wait.
    ///
    /// # Errors
    /// [`BrokerError::ScriptsRefused`], [`BrokerError::ScriptWaits`] for a script that
    /// fetches or waits, or [`BrokerError::NeedsApproval`] when it asks.
    pub(crate) fn check_script(
        &self,
        agent: AgentId,
        tab: TabId,
        evaluate: Option<&Evaluate>,
    ) -> Result<(), BrokerError> {
        if !self.approvals {
            return Ok(());
        }
        let mut state = self.state();
        let State { tabs, allowed, .. } = &mut *state;
        let Some(entry) = tabs.get_mut(&tab) else {
            return Ok(());
        };
        entry.authorize(agent, tab)?;
        let origin = origin(entry.url.as_ref());
        let site = host(entry.url.as_ref());
        match self.sites.get(&origin, SitePermission::AgentScripts) {
            Some(Decision::Allow) => return Ok(()),
            Some(Decision::Deny) => return Err(BrokerError::ScriptsRefused { site }),
            None => {}
        }
        if allowed.script_once.remove(&(agent, origin)) {
            return Ok(());
        }
        if evaluate.is_some_and(reading::waits) {
            tracing::info!(%agent, %tab, "script that waits refused");
            return Err(BrokerError::ScriptWaits);
        }
        let ask = Ask {
            kind: AskKind::Script,
            what: format!("run a script on {site}"),
            site,
            payment: false,
        };
        hold(entry, agent, None, ask.clone());
        notify(&state, tab);
        drop(state);
        tracing::info!(%agent, %tab, "script held for the human");
        Err(BrokerError::NeedsApproval {
            tab,
            what: ask.what,
        })
    }

    /// The human answered what `tab` waits on. An allowed commit runs now, before the
    /// tab goes back to the agent. Does nothing when the tab waits on nothing.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub async fn answer(&self, tab: TabId, answer: Answer) -> Result<(), BrokerError> {
        let (ask, held) = {
            let mut state = self.state();
            let entry = state
                .tabs
                .get_mut(&tab)
                .ok_or(BrokerError::UnknownTab(tab))?;
            let Control::AwaitingApproval { ask } = &entry.control else {
                return Ok(());
            };
            let Some(held) = entry.held.take() else {
                return Ok(());
            };
            (ask.clone(), held)
        };
        // An answer the card did not offer counts as the narrowest allow.
        let answer = if ask.answers().contains(&answer) {
            answer
        } else {
            Answer::Once
        };
        tracing::info!(%tab, agent = %held.agent, kind = ?ask.kind, ?answer, "human answered");
        let outcome = match (answer, held.action) {
            (Answer::Deny, _) => {
                if ask.kind == AskKind::Script {
                    self.remember_script(tab, Decision::Deny);
                }
                format!(
                    "the human did not allow {}. Do not try it another way. Tell the user",
                    ask.what
                )
            }
            (_, Some(action)) => {
                if answer == Answer::Site {
                    let key = (held.agent, self.tab_origin(tab));
                    self.state().allowed.commits.insert(key);
                }
                self.log
                    .append(held.agent, tab, LogEntry::Act(action.clone()));
                match self.run(crate::secrets::By::Approved, tab, action).await {
                    Ok(_) => format!("the human allowed {}, and it ran", ask.what),
                    Err(error) => format!("the human allowed {}, but it failed: {error}", ask.what),
                }
            }
            (_, None) => {
                if answer == Answer::Always {
                    self.remember_script(tab, Decision::Allow);
                    format!("the human allowed scripts on {}. Run it again", ask.site)
                } else {
                    let key = (held.agent, self.tab_origin(tab));
                    self.state().allowed.script_once.insert(key);
                    // Once lets one evaluate run. A rerun with two would ask again.
                    format!(
                        "the human allowed one script on {}. Run it again with one evaluate, \
                         since a second one asks again",
                        ask.site
                    )
                }
            }
        };
        let mut state = self.state();
        if let Some(entry) = state.tabs.get_mut(&tab) {
            entry.outcome = Some(outcome);
            // The human may have taken over while it ran. Then the tab stays theirs.
            if matches!(entry.control, Control::AwaitingApproval { .. }) {
                entry.control = Control::Agent;
                notify(&state, tab);
            }
        }
        Ok(())
    }

    /// The tab's origin, for keeping what the human allowed.
    fn tab_origin(&self, tab: TabId) -> String {
        origin(self.state().tabs.get(&tab).and_then(|t| t.url.as_ref()))
    }

    /// Keeps the human's answer on scripts for the tab's site.
    fn remember_script(&self, tab: TabId, decision: Decision) {
        let origin = self.tab_origin(tab);
        if let Err(error) = self
            .sites
            .set(&origin, [(SitePermission::AgentScripts, decision)])
        {
            tracing::warn!(%error, "could not keep the answer on scripts");
        }
    }
}

/// Holds an action, or a script, on `entry` and pauses the tab for the human.
fn hold(entry: &mut TabEntry, agent: AgentId, action: Option<Action>, ask: Ask) {
    entry.held = Some(Held { agent, action });
    entry.control = Control::AwaitingApproval { ask };
}

/// Drops what the tab held, as when the human takes over instead of answering, and
/// says so in the agent's next result.
pub(crate) fn drop_held(entry: &mut TabEntry) {
    let Control::AwaitingApproval { ask } = &entry.control else {
        return;
    };
    if entry.held.take().is_some() {
        entry.outcome = Some(format!(
            "the human did not answer about {}. It did not run",
            ask.what
        ));
    }
}

#[cfg(test)]
mod tests;
