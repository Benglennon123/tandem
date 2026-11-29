//! Recipes: the store, when they are on, and each agent's last proven run.
//!
//! The broker only keeps them. `tandem-mcp` runs the scripts, and `tandem-recipes`
//! owns the rules.

use std::sync::{Arc, PoisonError};

use tandem_core::AgentId;
use tandem_recipes::{Proven, RecipeStore};

use crate::Broker;

impl Broker {
    /// Turns recipes on, kept in `store`. Off by default.
    #[must_use]
    pub fn with_recipes(mut self, store: Arc<RecipeStore>) -> Self {
        self.recipes = Some(store);
        self
    }

    /// The recipe store, when recipes are on.
    #[must_use]
    pub fn recipes(&self) -> Option<&Arc<RecipeStore>> {
        self.recipes.as_ref()
    }

    /// Keeps `agent`'s last code mode run that returned without an error, for a save.
    pub fn set_proven(&self, agent: AgentId, proven: Proven) {
        self.proven
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(agent, proven);
    }

    /// `agent`'s last proven run, if any.
    #[must_use]
    pub fn proven(&self, agent: AgentId) -> Option<Proven> {
        self.proven
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&agent)
            .cloned()
    }

    /// Drops what `agent` proved, as when it disconnects.
    pub(crate) fn forget_proven(&self, agent: AgentId) {
        self.proven
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&agent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_session::SessionStore;

    #[test]
    fn a_proven_run_is_kept_per_agent_until_it_goes() {
        let dir = tempfile::tempdir().unwrap();
        let broker = Broker::new(Arc::new(SessionStore::new()))
            .with_recipes(Arc::new(RecipeStore::open(dir.path())));
        assert!(broker.recipes().is_some());
        let (a, b) = (AgentId::new(), AgentId::new());
        let proven = Proven {
            code: "return 1".to_owned(),
            ..Proven::default()
        };
        broker.set_proven(a, proven.clone());
        assert_eq!(broker.proven(a), Some(proven));
        assert_eq!(broker.proven(b), None);
        broker.agent_gone(a);
        assert_eq!(broker.proven(a), None);
    }
}
