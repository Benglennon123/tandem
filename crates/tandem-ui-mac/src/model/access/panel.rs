//! What VoiceOver says about the agent panel's buttons over an agent's page.

use super::Access;

/// The panel's action, "Take over" or "Hand back", with whom it is from or to.
/// `None` once the agent is done and there is nothing to do.
#[must_use]
pub fn action(word: &str, agent: &str) -> Option<Access> {
    let label = match word {
        "" => return None,
        "Take over" => format!("Take over from {agent}"),
        "Hand back" => format!("Hand back to {agent}"),
        "Keep control" => format!("Keep control so {agent} cannot take it back"),
        "Unlock" => format!("Let {agent} take it back"),
        other => other.to_owned(),
    };
    Some(Access::button(label))
}

/// The button that folds the open panel to its rail.
#[must_use]
pub fn fold() -> Access {
    Access::button("Fold agent panel")
}

/// The button that opens the panel from its rail.
#[must_use]
pub fn unfold() -> Access {
    Access::button("Show agent panel")
}

/// The button that plays the agent's steps.
#[must_use]
pub fn replay() -> Access {
    Access::button("Replay steps")
}

#[cfg(test)]
mod tests {
    use super::super::assert_good_label;
    use super::*;

    #[test]
    fn the_action_says_who_it_is_for() {
        assert_eq!(
            action("Take over", "claude").map(|a| a.label),
            Some("Take over from claude".to_owned())
        );
        assert_eq!(
            action("Hand back", "codex").map(|a| a.label),
            Some("Hand back to codex".to_owned())
        );
        assert!(action("", "claude").is_none());
    }

    #[test]
    fn every_panel_button_has_a_good_label() {
        let mut all = vec![fold(), unfold(), replay()];
        all.extend(action("Take over", "claude"));
        all.extend(action("Hand back", "claude"));
        all.extend(action("Keep control", "claude"));
        all.extend(action("Unlock", "claude"));
        for a in &all {
            assert_good_label(a);
        }
    }
}
