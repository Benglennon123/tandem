//! The scripted session the responsiveness benchmark runs inside the app.
//!
//! Each round switches tabs, opens and closes the command bar, opens a page in a
//! new tab and closes it, hides and shows the sidebar, and opens and closes a split.
//! Every step goes through the same path as the human's shortcut or command bar
//! pick, so it is timed from its start to the frame that shows it, as theirs are.
//! The app runs it only when the benchmark asks, with
//! `TANDEM_RESPONSIVENESS_SESSION`.

use std::time::Duration;

use super::keys::Command;
use super::split::SplitCommand;

/// The pause before each step: longer than any chrome animation, so each step
/// starts from rest.
pub const STEP_GAP: Duration = Duration::from_millis(500);

/// One step of the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptedStep {
    /// Runs a command, as its shortcut does.
    Command(Command),
    /// Closes the command bar, as Escape does.
    CloseCommandBar,
    /// Opens a URL in a new tab, as picking it in the command bar does.
    OpenInNewTab(String),
}

/// The steps of `rounds` rounds, opening `url` in each new tab.
#[must_use]
pub fn plan(rounds: usize, url: &str) -> Vec<ScriptedStep> {
    let split = Command::Split(SplitCommand::Toggle);
    let round = [
        ScriptedStep::Command(Command::NextTab),
        ScriptedStep::Command(Command::NextTab),
        ScriptedStep::Command(Command::PreviousTab),
        ScriptedStep::Command(Command::EditUrl),
        ScriptedStep::CloseCommandBar,
        ScriptedStep::OpenInNewTab(url.to_owned()),
        ScriptedStep::Command(Command::CloseTab),
        ScriptedStep::Command(Command::ToggleCompact),
        ScriptedStep::Command(Command::ToggleCompact),
        ScriptedStep::Command(split),
        ScriptedStep::Command(split),
    ];
    std::iter::repeat_n(round, rounds).flatten().collect()
}

/// Reads `TANDEM_RESPONSIVENESS_SESSION`: the number of rounds. None when unset,
/// zero or not a number.
#[must_use]
pub fn rounds_from(value: Option<&str>) -> Option<usize> {
    value?.trim().parse::<usize>().ok().filter(|&n| n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_round_toggles_back_to_where_it_started() {
        let steps = plan(1, "data:text/html,x");
        let count = |want: &ScriptedStep| steps.iter().filter(|s| *s == want).count();
        let compact = ScriptedStep::Command(Command::ToggleCompact);
        let split = ScriptedStep::Command(Command::Split(SplitCommand::Toggle));
        assert_eq!(count(&compact) % 2, 0);
        assert_eq!(count(&split) % 2, 0);
        let opened = steps
            .iter()
            .filter(|s| matches!(s, ScriptedStep::OpenInNewTab(_)))
            .count();
        assert_eq!(opened, count(&ScriptedStep::Command(Command::CloseTab)));
    }

    #[test]
    fn rounds_repeat_the_same_steps() {
        let one = plan(1, "u");
        let three = plan(3, "u");
        assert_eq!(three.len(), one.len() * 3);
        assert_eq!(three[one.len()..one.len() * 2], one[..]);
    }

    #[test]
    fn the_variable_needs_a_positive_count() {
        assert_eq!(rounds_from(Some("5")), Some(5));
        assert_eq!(rounds_from(Some(" 2 ")), Some(2));
        assert_eq!(rounds_from(Some("0")), None);
        assert_eq!(rounds_from(Some("many")), None);
        assert_eq!(rounds_from(None), None);
    }
}
