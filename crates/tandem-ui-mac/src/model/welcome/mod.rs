//! The first-run welcome: its steps, their words, how it moves between them, its
//! layout, and which Essentials to suggest.
//!
//! The welcome sits on the page sheet with the sidebar beside it, and what the
//! human picks shows in the sidebar as they pick it. It walks through import,
//! Essentials, connecting an agent and the default browser, one decision a step,
//! and leaves out a step with nothing to decide. It shows once. Search and what
//! macOS lets sites use are not here: they have good defaults, or are asked for
//! when a site needs them, and Settings has both.
//!
//! Essentials are suggested from history, which holds what the import brought in,
//! so the suggestions are the human's own sites.
//!
//! - `layout`: where everything sits on the sheet, from measured text heights.
//! - `suggest`: the Essentials to offer.
//! - `picks`: which of them are picked, and the grid they sit in.

mod layout;
mod picks;
mod suggest;

pub use layout::{BUTTON_HEIGHT, COLUMN, SHIFT, WelcomeHeights, WelcomeLayout};
pub use picks::{EssentialPicks, PICK_COLUMNS, PICK_GAP, PICK_ICON, PICK_TILE_HEIGHT, pick_grid};
pub use suggest::{EssentialSuggestion, MAX_SUGGESTIONS, PRESELECTED, suggest_essentials};

use crate::tokens::motion;

/// The quiet button that leaves the welcome from its first step. Escape does the
/// same from any step.
pub const SKIP_LABEL: &str = "Skip setup";
/// The quiet button that goes back a step.
pub const BACK_LABEL: &str = "Back";

/// One step of the welcome, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeStep {
    /// Import from other browsers.
    Import,
    /// Pick Essentials from history.
    Essentials,
    /// Connect an agent app.
    Agents,
    /// Make tandem the default browser.
    DefaultBrowser,
}

impl WelcomeStep {
    /// Every step, in order.
    pub const ALL: [Self; 4] = [
        Self::Import,
        Self::Essentials,
        Self::Agents,
        Self::DefaultBrowser,
    ];

    /// The name the settings file keeps this step under while the welcome is open,
    /// and telemetry sends.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Essentials => "essentials",
            Self::Agents => "agents",
            Self::DefaultBrowser => "default_browser",
        }
    }

    /// The step a settings file names, or `None` for a name this build does not know.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// The large serif line at the top.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Import => "Let's make it yours",
            Self::Essentials => "Keep these close",
            Self::Agents => "Who rides with you?",
            Self::DefaultBrowser => "Make it your browser",
        }
    }

    /// The line under the title.
    #[must_use]
    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Import => "Start with your bookmarks and history. You'll sign in to sites again.",
            Self::Essentials => "The sites you use most. They stay at the top of the sidebar.",
            Self::Agents => "Your agent works in its own tabs, beside yours.",
            Self::DefaultBrowser => "Links from other apps open here. macOS asks you to confirm.",
        }
    }

    /// The buttons that move on, from where the step stands.
    #[must_use]
    pub fn buttons(self, state: StepState) -> StepButtons {
        let (strong, quiet) = match (self, state) {
            (Self::Import, StepState::Busy) => (None, None),
            (Self::Import, StepState::Open) => (None, Some("Start fresh")),
            (Self::Agents, StepState::Open | StepState::Busy) => (None, Some("Later")),
            (Self::DefaultBrowser, StepState::Open) => (Some("Make default"), Some("Not now")),
            (Self::DefaultBrowser, StepState::Busy) => (None, Some("Not now")),
            (_, _) => (Some("Continue"), None),
        };
        StepButtons { strong, quiet }
    }
}

/// Where a step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    /// Nothing done yet.
    Open,
    /// Waiting on what the human started: an import, or macOS's question.
    Busy,
    /// Done, or nothing to do.
    Done,
}

/// The buttons that move on. The strong one is ink, and Return presses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepButtons {
    /// Does the step, or carries on once it is done.
    pub strong: Option<&'static str>,
    /// Moves on without it.
    pub quiet: Option<&'static str>,
}

/// How a step ended, as telemetry names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepEnd {
    /// The human did it.
    Done,
    /// The human moved on without it.
    Passed,
    /// The human left the welcome here.
    Left,
}

impl StepEnd {
    /// Its name in `welcome_step`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Passed => "passed",
            Self::Left => "left",
        }
    }
}

/// Which way a step change goes. Forward slides in from the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// To a later step.
    Forward,
    /// To an earlier step.
    Back,
}

/// How the new step comes in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepMotion {
    /// Where the new step starts, in points left (negative) or right (positive)
    /// of its place. It slides from there as it fades in.
    pub shift: f64,
    /// How long the fade and slide take, in seconds.
    pub duration: f64,
}

impl Direction {
    /// The motion this way. Reduce Motion keeps the fade and drops the slide.
    #[must_use]
    pub fn motion(self, reduce_motion: bool) -> StepMotion {
        if reduce_motion {
            return StepMotion {
                shift: 0.0,
                duration: motion::FAST,
            };
        }
        StepMotion {
            shift: match self {
                Self::Forward => SHIFT,
                Self::Back => -SHIFT,
            },
            duration: motion::BASE,
        }
    }
}

/// Where the human is in the welcome, and which steps it has for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WelcomeFlow {
    step: WelcomeStep,
    /// There are sites to suggest as Essentials.
    essentials: bool,
    /// Another app opens links.
    default_browser: bool,
}

impl WelcomeFlow {
    /// A flow on `step`, the first or where the welcome was left. It has every
    /// step until told otherwise.
    #[must_use]
    pub fn at(step: WelcomeStep) -> Self {
        Self {
            step,
            essentials: true,
            default_browser: true,
        }
    }

    /// The step showing.
    #[must_use]
    pub fn step(&self) -> WelcomeStep {
        self.step
    }

    /// Whether there is anything to pick on the Essentials step.
    pub fn set_essentials(&mut self, any: bool) {
        self.essentials = any;
    }

    /// Whether another app is the default browser.
    pub fn set_default_browser(&mut self, other: bool) {
        self.default_browser = other;
    }

    /// The steps this human gets. The one showing always counts.
    fn steps(&self) -> impl Iterator<Item = WelcomeStep> + '_ {
        WelcomeStep::ALL.into_iter().filter(|s| {
            *s == self.step
                || match s {
                    WelcomeStep::Import | WelcomeStep::Agents => true,
                    WelcomeStep::Essentials => self.essentials,
                    WelcomeStep::DefaultBrowser => self.default_browser,
                }
        })
    }

    fn place(&self) -> usize {
        self.steps().position(|s| s == self.step).unwrap_or(0)
    }

    /// Moves to the next step and returns it. `None` on the last: the welcome is done.
    pub fn forward(&mut self) -> Option<WelcomeStep> {
        let to = self.steps().nth(self.place() + 1)?;
        self.step = to;
        Some(to)
    }

    /// Moves to the step before and returns it. `None` on the first, which stays.
    pub fn back(&mut self) -> Option<WelcomeStep> {
        let to = self.steps().nth(self.place().checked_sub(1)?)?;
        self.step = to;
        Some(to)
    }

    /// True on the first step, where the quiet way out is to skip.
    #[must_use]
    pub fn is_first(&self) -> bool {
        self.place() == 0
    }

    /// Where this step sits, as "2 of 4".
    #[must_use]
    pub fn progress(&self) -> String {
        format!("{} of {}", self.place() + 1, self.steps().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(mut flow: WelcomeFlow) -> Vec<WelcomeStep> {
        let mut steps = vec![flow.step()];
        while let Some(step) = flow.forward() {
            steps.push(step);
        }
        steps
    }

    #[test]
    fn the_flow_walks_every_step_and_back() {
        let mut flow = WelcomeFlow::at(WelcomeStep::Import);
        assert_eq!(walk(flow), WelcomeStep::ALL);
        assert!(flow.is_first());
        assert_eq!(flow.back(), None);
        assert_eq!(flow.progress(), "1 of 4");
        assert_eq!(flow.forward(), Some(WelcomeStep::Essentials));
        assert_eq!(flow.progress(), "2 of 4");
        assert!(!flow.is_first());
        assert_eq!(flow.back(), Some(WelcomeStep::Import));
    }

    #[test]
    fn a_step_with_nothing_to_decide_is_left_out() {
        let mut flow = WelcomeFlow::at(WelcomeStep::Import);
        flow.set_essentials(false);
        flow.set_default_browser(false);
        assert_eq!(walk(flow), [WelcomeStep::Import, WelcomeStep::Agents]);
        assert_eq!(flow.forward(), Some(WelcomeStep::Agents));
        assert_eq!(flow.progress(), "2 of 2");
        assert_eq!(flow.back(), Some(WelcomeStep::Import));
    }

    #[test]
    fn the_step_showing_counts_even_when_left_out() {
        // Pressing Make default leaves nothing to decide on the step showing.
        let mut flow = WelcomeFlow::at(WelcomeStep::DefaultBrowser);
        flow.set_default_browser(false);
        assert_eq!(flow.progress(), "4 of 4");
        assert_eq!(flow.forward(), None);
    }

    #[test]
    fn every_step_can_be_passed_unless_it_waits_or_is_done() {
        for step in WelcomeStep::ALL {
            let done = step.buttons(StepState::Done);
            assert_eq!((done.strong, done.quiet), (Some("Continue"), None));
            let open = step.buttons(StepState::Open);
            assert!(open.strong.is_some() || open.quiet.is_some(), "{step:?}");
        }
        // Return must not skip what the human has not looked at.
        assert_eq!(WelcomeStep::Import.buttons(StepState::Open).strong, None);
        assert_eq!(WelcomeStep::Agents.buttons(StepState::Open).strong, None);
    }

    #[test]
    fn copy_is_calm() {
        for step in WelcomeStep::ALL {
            let b = step.buttons(StepState::Open);
            let words = [Some(step.title()), Some(step.subtitle()), b.strong, b.quiet];
            for line in words.into_iter().flatten() {
                assert!(!line.contains('!'), "{line}");
                assert!(line.starts_with(char::is_uppercase), "{line}");
            }
        }
    }

    #[test]
    fn steps_keep_their_keys() {
        for step in WelcomeStep::ALL {
            assert_eq!(WelcomeStep::from_key(step.key()), Some(step));
            assert!(tandem_telemetry::WELCOME_STEPS.contains(&step.key()));
        }
        // A step an older build left the welcome on starts it over.
        assert_eq!(WelcomeStep::from_key("permissions"), None);
        for end in [StepEnd::Done, StepEnd::Passed, StepEnd::Left] {
            assert!(tandem_telemetry::WELCOME_ENDS.contains(&end.name()));
        }
    }

    #[test]
    fn steps_slide_the_way_they_go_and_reduce_motion_only_fades() {
        assert!(Direction::Forward.motion(false).shift > 0.0);
        assert!(Direction::Back.motion(false).shift < 0.0);
        let still = Direction::Forward.motion(true);
        assert!(still.shift.abs() < f64::EPSILON);
        assert!((still.duration - motion::FAST).abs() < f64::EPSILON);
    }
}
