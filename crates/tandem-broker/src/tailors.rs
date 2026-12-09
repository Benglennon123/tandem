//! Tailors: agents try them on their own tab and hand them to the human for review.
//!
//! The broker keeps the store and the rules on who may change what. Agents may try a
//! tailor, propose one, and read the tailors of a page. Only the human approves, turns
//! on or off, and deletes. `tandem-tailors` owns the format and review. See
//! `docs/adr/0052-tailors-fit-a-site-to-you.md`.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tandem_core::trail::Step;
use tandem_core::{ActiveTailor, AgentId, LogEntry, RunAt, SitePattern, Snapshot, TabId};
use tandem_tailors::{Body, MadeBy, Tailor, TailorStore, TailorsError};

use crate::secrets::{By, Reads};
use crate::{Broker, BrokerError};

/// Code an agent tries on its tab.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TailorDraft {
    /// A style sheet.
    #[serde(default)]
    pub css: String,
    /// A script, or nothing.
    #[serde(default)]
    pub js: Option<String>,
    /// When the script runs.
    #[serde(default)]
    pub run_at: RunAt,
}

/// A tailor an agent hands to the human.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TailorProposal {
    /// A short line the human reads, such as "Hide Shorts".
    pub name: String,
    /// Where it applies. By default, the host of the agent's tab.
    #[serde(default)]
    pub sites: Option<Vec<String>>,
    /// The code.
    #[serde(flatten)]
    pub draft: TailorDraft,
    /// The ID of a tailor this one changes.
    #[serde(default)]
    pub replaces: Option<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn refused(error: TailorsError) -> BrokerError {
    BrokerError::Tailor(error.to_string())
}

impl Broker {
    /// Turns tailors on, kept in `store`. Off by default.
    #[must_use]
    pub fn with_tailors(mut self, store: Arc<TailorStore>) -> Self {
        self.tailors = Some(store);
        self
    }

    /// The tailor store, when tailors are on.
    #[must_use]
    pub fn tailors(&self) -> Option<&Arc<TailorStore>> {
        self.tailors.as_ref()
    }

    fn tailor_store(&self) -> Result<&Arc<TailorStore>, BrokerError> {
        self.tailors.as_ref().ok_or(BrokerError::TailorsOff)
    }

    /// The host of the page in `tab`, as a site pattern.
    fn tab_site(&self, tab: TabId) -> Result<SitePattern, BrokerError> {
        let url = self.state().tabs.get(&tab).and_then(|e| e.url.clone());
        url.and_then(|u| SitePattern::host_of(u.as_str()))
            .ok_or_else(|| BrokerError::Tailor("open the site in the tab first".to_owned()))
    }

    /// Tries `draft` on `agent`'s tab alone, now and on its loads, or takes the last
    /// try off with `None`. A script asks the human first, as page JavaScript does.
    /// Returns the errors its CSS or script raised.
    ///
    /// # Errors
    /// Tailors are off, authorization errors, the script waits for the human, or an
    /// engine error.
    pub async fn preview_tailor(
        &self,
        agent: AgentId,
        tab: TabId,
        draft: Option<TailorDraft>,
    ) -> Result<Vec<String>, BrokerError> {
        self.tailor_store()?;
        self.authorize(agent, tab)?;
        if draft.as_ref().is_some_and(|d| d.js.is_some()) {
            self.check_script(agent, tab)?;
        }
        let tailor = match draft {
            Some(draft) => Some(ActiveTailor {
                id: "preview".to_owned(),
                name: "preview".to_owned(),
                sites: vec![self.tab_site(tab)?],
                css: draft.css,
                js: draft.js,
                run_at: draft.run_at,
            }),
            None => None,
        };
        let trying = tailor.is_some();
        self.record(agent, tab, LogEntry::Tailor)?;
        // A draft runs in the page and on its next loads, so it counts as a script.
        let mut page = self
            .agent_page(By::Agent(agent), tab, Reads::Values)
            .await?;
        let errors = page.preview_tailor(tailor).await?;
        if trying {
            self.trail_read(tab, Step::TriedTailor, None);
        }
        Ok(errors)
    }

    /// Hands a tailor to the human for review. Nothing new runs until they approve it.
    ///
    /// # Errors
    /// Tailors are off, authorization errors, the tailor breaks a rule, or it has a
    /// script for a site where the human does not allow scripts.
    pub fn propose_tailor(
        &self,
        agent: AgentId,
        tab: TabId,
        proposal: TailorProposal,
    ) -> Result<Tailor, BrokerError> {
        let store = self.tailor_store()?;
        self.authorize(agent, tab)?;
        let sites = match proposal.sites {
            Some(sites) => sites
                .iter()
                .map(|s| SitePattern::parse(s).map_err(|e| BrokerError::Tailor(e.to_string())))
                .collect::<Result<Vec<_>, _>>()?,
            None => vec![self.tab_site(tab)?],
        };
        let draft = proposal.draft;
        if draft.js.as_deref().is_some_and(|js| !js.trim().is_empty())
            && let Some(site) = self.scripts_denied(tab)
        {
            return Err(BrokerError::ScriptsRefused { site });
        }
        let body = Body {
            name: proposal.name,
            sites,
            css: draft.css,
            js: draft.js,
            run_at: draft.run_at,
        };
        let made_by = MadeBy::Agent {
            name: self.agent_name(agent),
        };
        self.record(agent, tab, LogEntry::Tailor)?;
        let tailor = store
            .propose(proposal.replaces.as_deref(), body, made_by, now())
            .map_err(refused)?;
        tracing::info!(%agent, %tab, tailor = %tailor.id, "tailor waits for review");
        let name = tailor.name().to_owned();
        self.trail_read(tab, Step::ProposedTailor { name }, None);
        Ok(tailor)
    }

    /// Every tailor whose sites match `url`, waiting or not.
    ///
    /// # Errors
    /// Tailors are off, or the store cannot be read.
    pub fn tailors_for(&self, url: &str) -> Result<Vec<Tailor>, BrokerError> {
        self.tailor_store()?.for_page(url).map_err(refused)
    }

    /// Starts a snapshot's text with the tailors on its page, so an agent that cannot
    /// find something knows a tailor may hide it.
    pub(crate) fn note_tailors(&self, tab: TabId, snapshot: &mut Snapshot) {
        let Some(store) = &self.tailors else { return };
        let Some(url) = self.state().tabs.get(&tab).and_then(|e| e.url.clone()) else {
            return;
        };
        let set = store.active_set();
        let names: Vec<&str> = set
            .matching(url.as_str())
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        if !names.is_empty() {
            snapshot.text = format!("tailored: {}\n{}", names.join(", "), snapshot.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::Action;

    use super::*;
    use crate::test_engine::Recorder;

    async fn broker_on(url: &str) -> (Broker, AgentId, TabId, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(TailorStore::open(dir.path()));
        let broker = Broker::new()
            .with_backend(Arc::new(Recorder::default()))
            .with_approvals(false)
            .with_tailors(store);
        let agent = AgentId::new();
        let tab = broker.open_tab(agent).await.unwrap();
        let go = Action::Navigate {
            url: url::Url::parse(url).unwrap(),
        };
        broker.act(agent, tab, go).await.unwrap();
        (broker, agent, tab, dir)
    }

    fn proposal(js: Option<&str>) -> TailorProposal {
        TailorProposal {
            name: "Hide Shorts".to_owned(),
            draft: TailorDraft {
                css: "ytd-reel-shelf-renderer { display: none }".to_owned(),
                js: js.map(str::to_owned),
                run_at: RunAt::Ready,
            },
            ..TailorProposal::default()
        }
    }

    #[tokio::test]
    async fn a_proposal_waits_with_the_tabs_host_and_the_agents_name() {
        let (broker, agent, tab, _dir) = broker_on("https://www.youtube.com/feed").await;
        broker.set_agent_name(agent, "claude");
        let tailor = broker.propose_tailor(agent, tab, proposal(None)).unwrap();
        assert!(tailor.is_waiting());
        assert_eq!(
            tailor.made_by,
            MadeBy::Agent {
                name: "claude".to_owned()
            }
        );
        let body = tailor.body().unwrap();
        assert_eq!(body.sites[0].to_string(), "www.youtube.com");
        assert!(broker.tailors().unwrap().active_set().tailors.is_empty());
        let listed = broker.tailors_for("https://www.youtube.com/").unwrap();
        assert_eq!(listed.len(), 1);
    }

    #[tokio::test]
    async fn only_the_tabs_owner_proposes_and_sites_are_checked() {
        let (broker, _agent, tab, _dir) = broker_on("https://www.youtube.com/").await;
        let other = AgentId::new();
        let err = broker
            .propose_tailor(other, tab, proposal(None))
            .unwrap_err();
        assert!(matches!(err, BrokerError::NotOwner { .. }), "{err}");
        let (broker, agent, tab, _dir) = broker_on("https://www.youtube.com/").await;
        let mut bad = proposal(None);
        bad.sites = Some(vec!["youtube.com/feed".to_owned()]);
        let err = broker.propose_tailor(agent, tab, bad).unwrap_err();
        assert_eq!(err.code(), "tailor_refused", "{err}");
    }

    #[tokio::test]
    async fn without_a_store_tailors_are_off() {
        let broker = Broker::new()
            .with_backend(Arc::new(Recorder::default()))
            .with_approvals(false);
        let agent = AgentId::new();
        let tab = broker.open_tab(agent).await.unwrap();
        let err = broker
            .propose_tailor(agent, tab, proposal(None))
            .unwrap_err();
        assert!(matches!(err, BrokerError::TailorsOff));
        assert!(broker.preview_tailor(agent, tab, None).await.is_err());
    }

    #[tokio::test]
    async fn a_preview_runs_on_the_page_and_shows_in_the_trail() {
        let (broker, agent, tab, _dir) = broker_on("https://www.youtube.com/").await;
        let draft = TailorDraft {
            css: "a{}".to_owned(),
            ..TailorDraft::default()
        };
        let errors = broker
            .preview_tailor(agent, tab, Some(draft))
            .await
            .unwrap();
        assert!(errors.is_empty());
        let logged = broker.log().for_agent(agent);
        assert!(logged.iter().any(|r| r.entry == LogEntry::Tailor));
    }

    #[tokio::test]
    async fn a_preview_waits_for_the_clearing_and_is_shed_for_the_human() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Recorder::default();
        let calls = engine.calls();
        let human = TabId::new();
        engine.set_human_tabs(&[human]);
        let broker = Broker::new()
            .with_backend(Arc::new(engine))
            .with_approvals(false)
            .with_tailors(Arc::new(TailorStore::open(dir.path())));
        let agent = AgentId::new();
        broker.take_tab(agent, human).await.unwrap();
        let draft = TailorDraft {
            js: Some("go()".to_owned()),
            ..TailorDraft::default()
        };
        broker
            .preview_tailor(agent, human, Some(draft))
            .await
            .unwrap();
        broker.human_takeover(human).unwrap();
        broker.shed_scripts(human).await;
        let calls = calls.lock().unwrap().clone();
        let at = |what: &str| calls.iter().position(|c| c.starts_with(what)).unwrap();
        assert!(at("clear_secrets") < at("preview_tailor"), "{calls:?}");
        assert!(at("preview_tailor") < at("shed_scripts"), "{calls:?}");
    }

    #[tokio::test]
    async fn snapshots_name_the_tailors_on_the_page() {
        let (broker, agent, tab, _dir) = broker_on("https://www.youtube.com/").await;
        let store = Arc::clone(broker.tailors().unwrap());
        let tailor = broker.propose_tailor(agent, tab, proposal(None)).unwrap();
        let options = tandem_core::SnapshotOptions::default();
        let before = broker.snapshot(agent, tab, options.clone()).await.unwrap();
        assert!(!before.text.starts_with("tailored:"));
        store.approve(&tailor.id).unwrap();
        let after = broker.snapshot(agent, tab, options).await.unwrap();
        assert!(
            after.text.starts_with("tailored: Hide Shorts\n"),
            "{}",
            after.text
        );
    }
}
