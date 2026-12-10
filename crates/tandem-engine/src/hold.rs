//! Whether the human has an agent's tab, shared by the broker, which decides, and the
//! page, which must know at once. See ADR 0073, decision 6.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Who a page an agent owns works for right now. The broker sets it with each change of
/// control. The engine reads it from any thread as dialogs, downloads, console messages
/// and requests arrive. Cheap to clone. Clones share one state.
#[derive(Debug, Clone, Default)]
pub struct HumanHold(Arc<State>);

#[derive(Debug, Default)]
struct State {
    human: AtomicBool,
    private: AtomicBool,
}

impl HumanHold {
    /// The human has the tab.
    pub fn human_took(&self) {
        self.0.private.store(true, Ordering::SeqCst);
        self.0.human.store(true, Ordering::SeqCst);
    }

    /// The agent has the tab. What the page does still belongs to the human until
    /// [`HumanHold::cleared`].
    pub fn human_left(&self) {
        self.0.human.store(false, Ordering::SeqCst);
    }

    /// The page was cleared of what the human left in it, and is the agent's to read.
    pub fn cleared(&self) {
        if !self.human_drives() {
            self.0.private.store(false, Ordering::SeqCst);
        }
    }

    /// Whether the human has the tab. Its dialogs and downloads are theirs.
    #[must_use]
    pub fn human_drives(&self) -> bool {
        self.0.human.load(Ordering::SeqCst)
    }

    /// Whether what the page logs is the human's: they have the tab, or had it and the
    /// page has not been cleared since. Nothing may be kept for the agent.
    #[must_use]
    pub fn is_private(&self) -> bool {
        self.0.private.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_stays_private_until_it_is_cleared() {
        let hold = HumanHold::default();
        let seen = hold.clone();
        assert!(!seen.human_drives() && !seen.is_private());
        hold.human_took();
        hold.cleared();
        assert!(seen.human_drives() && seen.is_private());
        hold.human_left();
        assert!(!seen.human_drives() && seen.is_private());
        hold.cleared();
        assert!(!seen.is_private());
    }
}
