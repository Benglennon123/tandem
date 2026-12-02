//! Site rules: the human's wishes for a site, told to every agent working there.
//! See ADR 0051.
//!
//! The broker tells an agent a site's rules the first time its tab reaches the site,
//! in the action's result, and again in its tab list. An agent may add a rule for the
//! site its tab is on, and remove one it added itself in the same session, as when it
//! saved the wrong one. Never the human's, and never another agent's, so nothing a page
//! talks an agent into can loosen the human's limits. Rules are guidance. The
//! approvals in `guard` are what stop an agent.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tandem_core::site_rule::brief;
use tandem_core::trail::Step;
use tandem_core::{AgentId, RuleAuthor, SiteRule, TabId};
use tandem_site_rules::{SitePattern, SiteRuleStore};
use url::Url;

use crate::{Broker, BrokerError, State, TabInfo};

/// What each agent's session knows of site rules.
#[derive(Debug, Default)]
pub(crate) struct Told {
    /// The sites each agent was told the rules of, by host.
    sites: HashSet<(AgentId, String)>,
    /// Briefs to include in the agent's next tool response.
    pending: HashMap<AgentId, Vec<String>>,
    /// The rules each agent added, which it may remove.
    added: HashMap<AgentId, Vec<SiteRule>>,
}

impl Told {
    /// Forgets `agent`, as when it disconnects. A new session hears the rules again,
    /// and can no longer remove what the old one added.
    pub(crate) fn forget(&mut self, agent: AgentId) {
        self.sites.retain(|(a, _)| *a != agent);
        self.pending.remove(&agent);
        self.added.remove(&agent);
    }
}

impl Broker {
    /// Keeps site rules in `store`. Without one, agents hear no rules and cannot add any.
    #[must_use]
    pub fn with_site_rules(mut self, store: Arc<SiteRuleStore>) -> Self {
        self.site_rules = Some(store);
        self
    }

    /// What an agent is told about `url`'s rules, or `None` when it has none.
    fn rules_brief(&self, url: &Url) -> Option<String> {
        let store = self.site_rules.as_ref()?;
        let host = url.host_str().filter(|h| !h.is_empty())?;
        match store.for_url(url) {
            Ok(rules) => brief(host, &rules),
            Err(error) => {
                tracing::warn!(%error, "could not read site rules");
                None
            }
        }
    }

    /// The rules of the site `url` is on, the first time `agent` reaches it in this
    /// session. `None` after that, and for a site with no rules.
    pub(crate) fn first_rules(&self, agent: AgentId, url: Option<&Url>) -> Option<String> {
        let url = url?;
        let host = url.host_str()?.to_ascii_lowercase();
        if self.state().told.sites.contains(&(agent, host.clone())) {
            return None;
        }
        let rules = self.rules_brief(url)?;
        let mut state = self.state();
        if !state.told.sites.insert((agent, host)) {
            return None;
        }
        state
            .told
            .pending
            .entry(agent)
            .or_default()
            .push(rules.clone());
        Some(rules)
    }

    /// Takes the new site rule briefs for this agent's tool response.
    pub fn take_site_rule_briefs(&self, agent: AgentId) -> Vec<String> {
        self.state().told.pending.remove(&agent).unwrap_or_default()
    }

    /// Adds each tab's site rules to `tabs`, for the agent's tab list.
    pub(crate) fn with_rules(&self, mut tabs: Vec<TabInfo>) -> Vec<TabInfo> {
        if self.site_rules.is_none() {
            return tabs;
        }
        for tab in &mut tabs {
            tab.site_rules = tab.url.as_ref().and_then(|u| self.rules_brief(u));
        }
        tabs
    }

    /// Saves a rule for the site `agent`'s tab is on. The human sees it in the tab's trail and in Settings.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`], [`BrokerError::NotOwner`], [`BrokerError::Paused`], or
    /// [`BrokerError::SiteRule`] when the tab has no site, or the rule is empty, too
    /// long, or one too many for the site.
    pub fn add_site_rule(
        &self,
        agent: AgentId,
        tab: TabId,
        text: &str,
    ) -> Result<SiteRule, BrokerError> {
        let author = RuleAuthor::Agent(self.agent_name(agent));
        let mut state = self.state();
        let (store, site) = self.rule_site(&state, agent, tab)?;
        let rule = store
            .add(&site, text, author)
            .map_err(|e| BrokerError::SiteRule(e.to_string()))?;
        tracing::info!(%agent, %tab, id = rule.id, "agent added a site rule");
        state
            .told
            .added
            .entry(agent)
            .or_default()
            .push(rule.clone());
        if let Some(hook) = &state.on_trail {
            hook(
                tab,
                Step::AddedRule {
                    site: rule.site.clone(),
                    text: rule.text.clone(),
                },
            );
        }
        Ok(rule)
    }

    /// Removes a rule `agent` added in this session for the site its tab is on, by
    /// its text, as when it saved the wrong one.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`], [`BrokerError::NotOwner`], [`BrokerError::Paused`], or
    /// [`BrokerError::SiteRule`] when no rule of this agent's session has that text
    /// on the site.
    pub fn remove_site_rule(
        &self,
        agent: AgentId,
        tab: TabId,
        text: &str,
    ) -> Result<(), BrokerError> {
        let mut state = self.state();
        let (store, site) = self.rule_site(&state, agent, tab)?;
        let site = site.to_string();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let missing = || {
            BrokerError::SiteRule(format!(
                "No rule you added for {site} in this session matches"
            ))
        };
        let added = state.told.added.get_mut(&agent).ok_or_else(missing)?;
        for index in (0..added.len()).rev() {
            let original = &added[index];
            if original.site != site || original.text != text {
                continue;
            }
            let removed = store
                .remove_agent_rule(original)
                .map_err(|e| BrokerError::SiteRule(e.to_string()))?;
            let rule = added.remove(index);
            if removed {
                tracing::info!(%agent, %tab, id = rule.id, "agent removed its site rule");
                if let Some(hook) = &state.on_trail {
                    hook(
                        tab,
                        Step::RemovedRule {
                            site: rule.site,
                            text: rule.text,
                        },
                    );
                }
                return Ok(());
            }
        }
        Err(missing())
    }

    /// The store, and the exact site of `agent`'s tab, for adding or removing a rule.
    fn rule_site(
        &self,
        state: &State,
        agent: AgentId,
        tab: TabId,
    ) -> Result<(&SiteRuleStore, SitePattern), BrokerError> {
        state.halts.check(agent)?;
        let entry = state.tabs.get(&tab).ok_or(BrokerError::UnknownTab(tab))?;
        entry.authorize(agent, tab)?;
        let store = self
            .site_rules
            .as_deref()
            .ok_or_else(|| BrokerError::SiteRule("this browser keeps no site rules".to_owned()))?;
        let site = entry
            .url
            .as_ref()
            .and_then(SitePattern::for_url)
            .ok_or_else(|| {
                BrokerError::SiteRule("the tab is on no site yet. Navigate first".to_owned())
            })?;
        Ok((store, site))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tandem_core::Action;

    use super::*;
    use crate::test_engine::Recorder;

    fn store_with(rules: &[(&str, &str)]) -> Arc<SiteRuleStore> {
        let store = SiteRuleStore::in_memory().unwrap();
        for (site, text) in rules {
            store
                .add(&SitePattern::parse(site).unwrap(), text, RuleAuthor::Human)
                .unwrap();
        }
        Arc::new(store)
    }

    fn broker(store: Arc<SiteRuleStore>) -> Broker {
        Broker::new()
            .with_backend(Arc::new(Recorder::default()))
            .with_site_rules(store)
    }

    fn go(to: &str) -> Action {
        Action::Navigate {
            url: Url::parse(to).unwrap(),
        }
    }

    #[tokio::test]
    async fn an_agent_hears_a_sites_rules_once() {
        let b = broker(store_with(&[("*.bank.example", "Never submit forms")]));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();

        let first = b
            .act(agent, tab, go("https://mail.bank.example/"))
            .await
            .unwrap();
        assert_eq!(
            first.site_rules.as_deref(),
            Some("rules for mail.bank.example. Follow them:\n- Never submit forms")
        );
        assert_eq!(b.take_site_rule_briefs(agent), [first.site_rules.unwrap()]);
        let again = b
            .act(agent, tab, go("https://mail.bank.example/x"))
            .await
            .unwrap();
        assert_eq!(again.site_rules, None);
        assert!(b.take_site_rule_briefs(agent).is_empty());
        let elsewhere = b
            .act(agent, tab, go("https://other.example/"))
            .await
            .unwrap();
        assert_eq!(elsewhere.site_rules, None);

        // The tab list always shows them, and a new session hears them again.
        b.act(agent, tab, go("https://bank.example/"))
            .await
            .unwrap();
        assert!(b.tabs(agent)[0].site_rules.is_some());
        b.agent_gone(agent);
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let first = b
            .act(agent, tab, go("https://bank.example/"))
            .await
            .unwrap();
        assert!(first.site_rules.is_some());
    }

    #[tokio::test]
    async fn an_agent_adds_a_rule_for_its_tabs_site() {
        let store = store_with(&[]);
        let steps = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&steps);
        let b = broker(Arc::clone(&store)).with_trail_hook(Arc::new(move |_, step| {
            seen.lock().unwrap().push(step);
        }));
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude");
        let tab = b.open_tab(agent).await.unwrap();

        assert!(matches!(
            b.add_site_rule(agent, tab, "Never buy here"),
            Err(BrokerError::SiteRule(_))
        ));
        b.act(agent, tab, go("https://Shop.example/cart"))
            .await
            .unwrap();
        let rule = b.add_site_rule(agent, tab, " Never buy here ").unwrap();
        assert_eq!(rule.site, "shop.example");
        assert_eq!(rule.text, "Never buy here");
        assert_eq!(rule.added_by, RuleAuthor::Agent("claude".into()));
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(steps.lock().unwrap().contains(&Step::AddedRule {
            site: "shop.example".into(),
            text: "Never buy here".into(),
        }));
        assert!(matches!(
            b.add_site_rule(agent, tab, ""),
            Err(BrokerError::SiteRule(_))
        ));
        assert!(matches!(
            b.add_site_rule(AgentId::new(), tab, "Not mine"),
            Err(BrokerError::NotOwner { .. })
        ));
    }

    #[tokio::test]
    async fn an_agent_removes_only_its_own_rules_from_this_session() {
        let store = store_with(&[("shop.example", "The human's rule")]);
        let b = broker(Arc::clone(&store));
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude");
        let tab = b.open_tab(agent).await.unwrap();
        b.act(agent, tab, go("https://shop.example/"))
            .await
            .unwrap();

        // Never the human's.
        assert!(matches!(
            b.remove_site_rule(agent, tab, "The human's rule"),
            Err(BrokerError::SiteRule(_))
        ));
        b.add_site_rule(agent, tab, "Wrong rule").unwrap();
        b.add_site_rule(agent, tab, "Right rule").unwrap();
        // Never another agent's.
        let other = AgentId::new();
        let theirs = b.open_tab(other).await.unwrap();
        b.act(other, theirs, go("https://shop.example/"))
            .await
            .unwrap();
        assert!(b.remove_site_rule(other, theirs, "Wrong rule").is_err());

        b.remove_site_rule(agent, tab, " Wrong  rule ").unwrap();
        let left: Vec<_> = store.list().unwrap().into_iter().map(|r| r.text).collect();
        assert_eq!(left, ["The human's rule", "Right rule"]);
        assert!(b.remove_site_rule(agent, tab, "Wrong rule").is_err());

        // A new session cannot remove what the old one added.
        b.agent_gone(agent);
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.act(agent, tab, go("https://shop.example/"))
            .await
            .unwrap();
        assert!(b.remove_site_rule(agent, tab, "Right rule").is_err());
    }

    #[tokio::test]
    async fn an_agent_cannot_remove_a_rule_the_human_edited_or_replaced() {
        let store = store_with(&[]);
        let b = broker(Arc::clone(&store));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        b.act(agent, tab, go("https://shop.example/"))
            .await
            .unwrap();

        let site = SitePattern::parse("shop.example").unwrap();
        let rule = b.add_site_rule(agent, tab, "Wrong rule").unwrap();
        store.edit(rule.id, &site, "Corrected rule").unwrap();
        assert!(b.remove_site_rule(agent, tab, "Wrong rule").is_err());
        assert!(b.remove_site_rule(agent, tab, "Corrected rule").is_err());

        let rule = b.add_site_rule(agent, tab, "Shared wording").unwrap();
        store.remove(rule.id).unwrap();
        let replacement = store.add(&site, &rule.text, rule.added_by).unwrap();
        assert_ne!(replacement.id, rule.id);
        assert!(b.remove_site_rule(agent, tab, "Shared wording").is_err());
        assert!(store.list().unwrap().contains(&replacement));
    }

    #[tokio::test]
    async fn without_a_store_nothing_is_said() {
        let b = Broker::new().with_backend(Arc::new(Recorder::default()));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let done = b
            .act(agent, tab, go("https://bank.example/"))
            .await
            .unwrap();
        assert_eq!(done.site_rules, None);
        assert!(b.add_site_rule(agent, tab, "x").is_err());
    }
}
