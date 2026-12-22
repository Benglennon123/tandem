//! The first-run welcome: its steps, their words, how it moves between them, its
//! layout, and which Essentials to suggest.
//!
//! The welcome fills the main window on first launch and walks through import,
//! Essentials, search, permissions, the default browser and connecting an agent, one
//! step at a time. It shows once. The permissions step asks macOS for everything sites may need up
//! front, so its prompts do not land in the middle of a call or a sign-in.
//! Essentials are suggested from history, which holds what the import brought in,
//! so the suggestions are the human's own sites.
//!
//! - `landing`: what the window shows as the welcome leaves.
//! - `layout`: where everything sits in the window, from measured text heights.
//! - `suggest`: the Essentials to offer.
//! - `picks`: which of them are picked, and the grid they sit in.

mod landing;
mod layout;
mod picks;
mod suggest;

pub use landing::Landing;
pub use layout::{BUTTON_HEIGHT, COLUMN, PROGRESS_HEIGHT, SHIFT, WelcomeHeights, WelcomeLayout};
pub use picks::{EssentialPicks, PICK_COLUMNS, PICK_GAP, PICK_ICON, PICK_TILE_HEIGHT, pick_grid};
pub use suggest::{
    EssentialSuggestion, MAX_SUGGESTIONS, NO_SUGGESTIONS, PRESELECTED, suggest_essentials,
};

use crate::tokens::motion;

/// The quiet button that leaves the welcome without finishing it. Escape does the same.
pub const SKIP_LABEL: &str = "Skip setup";

/// One step of the welcome, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeStep {
    /// The greeting.
    Hello,
    /// Import from other browsers.
    Import,
    /// Pick Essentials from history.
    Essentials,
    /// Pick a search engine.
    Search,
    /// Ask macOS for what sites may need: camera, microphone, Bluetooth and more.
    Permissions,
    /// Make tandem the default browser.
    DefaultBrowser,
    /// Connect an agent app. Last, since its first task is done in the agent.
    Agents,
}

impl WelcomeStep {
    /// Every step, in order.
    pub const ALL: [Self; 7] = [
        Self::Hello,
        Self::Import,
        Self::Essentials,
        Self::Search,
        Self::Permissions,
        Self::DefaultBrowser,
        Self::Agents,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// The step after this one, or `None` on the last.
    #[must_use]
    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    /// The step before this one, or `None` on the first.
    #[must_use]
    pub fn back(self) -> Option<Self> {
        self.index().checked_sub(1).map(|i| Self::ALL[i])
    }

    /// The name the settings file keeps this step under, while the welcome is open.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Hello => "hello",
            Self::Import => "import",
            Self::Essentials => "essentials",
            Self::Search => "search",
            Self::Permissions => "permissions",
            Self::DefaultBrowser => "default_browser",
            Self::Agents => "agents",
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
            Self::Hello => "Welcome to tandem",
            Self::Import => "Bring your browsing with you",
            Self::Essentials => "Pick your Essentials",
            Self::Search => "Choose how you search",
            Self::Permissions => "Allow what sites may ask for",
            Self::DefaultBrowser => "Make tandem yours",
            Self::Agents => "Connect your agent",
        }
    }

    /// The line under the title.
    #[must_use]
    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Hello => {
                "Your browser, with your agents riding along. A few quick choices and you are set. \
                 tandem blocks ads and trackers, and shares anonymous usage and crash reports \
                 to get better. Turn any of them off below."
            }
            Self::Import => "Your folders land in the sidebar and your sites in the command bar.",
            Self::Essentials => {
                "The sites you use most, kept at the top of every space. Pick them from your history."
            }
            Self::Search => "You can change this any time in Settings.",
            Self::Permissions => {
                "Answer each one now, not in the middle of a call or a sign-in. Sites still need your yes."
            }
            Self::DefaultBrowser => "Open links from other apps here, in a new tab.",
            Self::Agents => {
                "Optional. It works in its own tabs, beside yours. You can do this later on the agents page."
            }
        }
    }

    /// The title of the button that moves on.
    #[must_use]
    pub fn next_label(self) -> &'static str {
        match self {
            Self::Hello => "Get started",
            Self::Agents => "Start browsing",
            _ => "Continue",
        }
    }

    /// Where this step sits, as "2 of 5". Empty on the greeting.
    #[must_use]
    pub fn progress(self) -> String {
        match self {
            Self::Hello => String::new(),
            _ => format!("{} of {}", self.index(), Self::ALL.len() - 1),
        }
    }

    /// How far through the welcome this step is: 0 on the greeting, 1 on the last
    /// step. The progress bar fills to this share of its track.
    #[must_use]
    pub fn fraction(self) -> f64 {
        // Seven steps at most, so the casts are exact.
        #[allow(clippy::cast_precision_loss)]
        let share = self.index() as f64 / (Self::ALL.len() - 1) as f64;
        share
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

/// A move from one step to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    /// The step that was showing.
    pub from: WelcomeStep,
    /// The step that shows now.
    pub to: WelcomeStep,
    /// Which way it goes.
    pub direction: Direction,
}

/// How the new step comes in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepMotion {
    /// Where the new step starts, in points left (negative) or right (positive)
    /// of its place. It slides from there as it fades in.
    pub shift: f64,
    /// How long the fade and slide take, in seconds.
    pub duration: f64,
    /// How long the progress bar takes to reach its new length, in seconds.
    pub progress: f64,
}

impl Transition {
    /// The motion for this change. Reduce Motion keeps the fade and drops the slide.
    #[must_use]
    pub fn motion(self, reduce_motion: bool) -> StepMotion {
        if reduce_motion {
            return StepMotion {
                shift: 0.0,
                duration: motion::FAST,
                progress: 0.0,
            };
        }
        let shift = match self.direction {
            Direction::Forward => SHIFT,
            Direction::Back => -SHIFT,
        };
        StepMotion {
            shift,
            duration: motion::BASE,
            progress: motion::LAYOUT_MIN,
        }
    }
}

/// Where the human is in the welcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WelcomeFlow {
    step: WelcomeStep,
}

impl Default for WelcomeFlow {
    fn default() -> Self {
        Self::new()
    }
}

impl WelcomeFlow {
    /// A flow on the greeting.
    #[must_use]
    pub fn new() -> Self {
        Self {
            step: WelcomeStep::Hello,
        }
    }

    /// A flow on `step`, to pick the welcome up where it was left.
    #[must_use]
    pub fn at(step: WelcomeStep) -> Self {
        Self { step }
    }

    /// The step showing.
    #[must_use]
    pub fn step(&self) -> WelcomeStep {
        self.step
    }

    /// Moves to the next step. `None` on the last step: the welcome is done.
    pub fn forward(&mut self) -> Option<Transition> {
        let to = self.step.next()?;
        Some(self.go(to, Direction::Forward))
    }

    /// Moves to the step before. `None` on the greeting, which stays.
    pub fn back(&mut self) -> Option<Transition> {
        let to = self.step.back()?;
        Some(self.go(to, Direction::Back))
    }

    /// True when the Back button should show.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        self.step.back().is_some()
    }

    fn go(&mut self, to: WelcomeStep, direction: Direction) -> Transition {
        let from = std::mem::replace(&mut self.step, to);
        Transition {
            from,
            to,
            direction,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_walk_in_order() {
        assert_eq!(WelcomeStep::Hello.back(), None);
        assert_eq!(WelcomeStep::Hello.next(), Some(WelcomeStep::Import));
        assert_eq!(WelcomeStep::Search.back(), Some(WelcomeStep::Essentials));
        assert_eq!(WelcomeStep::Agents.next(), None);
        assert_eq!(WelcomeStep::Hello.progress(), "");
        assert_eq!(WelcomeStep::Import.progress(), "1 of 6");
        assert_eq!(WelcomeStep::Search.next(), Some(WelcomeStep::Permissions));
        assert_eq!(
            WelcomeStep::DefaultBrowser.back(),
            Some(WelcomeStep::Permissions)
        );
        assert_eq!(WelcomeStep::DefaultBrowser.next_label(), "Continue");
        assert_eq!(WelcomeStep::Agents.progress(), "6 of 6");
        assert_eq!(WelcomeStep::Agents.next_label(), "Start browsing");
    }

    #[test]
    fn every_step_is_kept() {
        assert_eq!(
            WelcomeStep::ALL,
            [
                WelcomeStep::Hello,
                WelcomeStep::Import,
                WelcomeStep::Essentials,
                WelcomeStep::Search,
                WelcomeStep::Permissions,
                WelcomeStep::DefaultBrowser,
                WelcomeStep::Agents,
            ]
        );
    }

    #[test]
    fn progress_fills_from_nothing_to_full() {
        assert!(WelcomeStep::Hello.fraction().abs() < f64::EPSILON);
        assert!((WelcomeStep::Search.fraction() - 0.5).abs() < f64::EPSILON);
        assert!((WelcomeStep::Agents.fraction() - 1.0).abs() < f64::EPSILON);
        let fractions: Vec<f64> = WelcomeStep::ALL.iter().map(|s| s.fraction()).collect();
        assert!(fractions.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn copy_is_calm() {
        for step in WelcomeStep::ALL {
            for line in [step.title(), step.subtitle(), step.next_label()] {
                assert!(!line.contains('!'), "{line}");
                assert!(
                    line.chars().next().is_some_and(char::is_uppercase),
                    "{line}"
                );
            }
        }
        assert!(WelcomeStep::Hello.title().contains("tandem"));
        // Telemetry is on by default, so the first screen says so and where to stop it.
        assert!(WelcomeStep::Hello.subtitle().contains("crash reports"));
        assert!(!SKIP_LABEL.contains('!'));
    }

    #[test]
    fn the_flow_walks_forward_and_back() {
        let mut flow = WelcomeFlow::new();
        assert!(!flow.can_go_back());
        assert_eq!(flow.back(), None);
        let t = flow.forward();
        assert_eq!(
            t,
            Some(Transition {
                from: WelcomeStep::Hello,
                to: WelcomeStep::Import,
                direction: Direction::Forward,
            })
        );
        assert!(flow.can_go_back());
        let t = flow.back();
        assert_eq!(t.map(|t| t.direction), Some(Direction::Back));
        assert_eq!(flow.step(), WelcomeStep::Hello);
    }

    #[test]
    fn the_last_step_finishes() {
        let mut flow = WelcomeFlow::new();
        let mut steps = vec![flow.step()];
        while let Some(t) = flow.forward() {
            steps.push(t.to);
        }
        assert_eq!(steps, WelcomeStep::ALL);
        assert_eq!(flow.step(), WelcomeStep::Agents);
        assert_eq!(flow.forward(), None);
    }

    #[test]
    fn steps_keep_their_keys() {
        for step in WelcomeStep::ALL {
            assert_eq!(WelcomeStep::from_key(step.key()), Some(step));
        }
        assert_eq!(WelcomeStep::from_key("later"), None);
    }

    #[test]
    fn a_resumed_flow_carries_on_from_its_step() {
        let mut flow = WelcomeFlow::at(WelcomeStep::Permissions);
        assert!(flow.can_go_back());
        assert_eq!(
            flow.forward().map(|t| t.to),
            Some(WelcomeStep::DefaultBrowser)
        );
        assert_eq!(flow.back().map(|t| t.to), Some(WelcomeStep::Permissions));
    }

    #[test]
    fn steps_slide_the_way_they_go_within_the_motion_range() {
        let forward = Transition {
            from: WelcomeStep::Hello,
            to: WelcomeStep::Import,
            direction: Direction::Forward,
        };
        let back = Transition {
            direction: Direction::Back,
            ..forward
        };
        let m = forward.motion(false);
        assert!(m.shift > 0.0);
        assert!(back.motion(false).shift < 0.0);
        for d in [m.duration, m.progress] {
            assert!((motion::FAST..=motion::LAYOUT_MAX).contains(&d), "{d}");
        }
    }

    #[test]
    fn reduce_motion_only_fades() {
        let t = Transition {
            from: WelcomeStep::Import,
            to: WelcomeStep::Essentials,
            direction: Direction::Forward,
        };
        let m = t.motion(true);
        assert!(m.shift.abs() < f64::EPSILON);
        assert!(m.progress.abs() < f64::EPSILON);
        assert!((m.duration - motion::FAST).abs() < f64::EPSILON);
    }
}
