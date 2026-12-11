//! Decides whether Chromium may start, from what looking its key up found.
//!
//! Pure, so every case has a test. The rules, from ADR 0073:
//!
//! | Lookup | Profile used the real key before | Chromium |
//! | --- | --- | --- |
//! | found | either | starts |
//! | missing | no: new, or from a build on the mock keychain | starts, and makes the key |
//! | missing | yes | waits: the human can try again, or choose a new key |
//! | failed | either | waits: the human can try again |
//!
//! A missing key over a used profile may still be on its way through iCloud Keychain.
//! Chromium never makes a new key then unless the human chose to: two keys meeting in
//! iCloud would leave one Mac with the other's.

use std::time::Duration;

/// What looking Chromium's key up found. Never the key itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// The key is there and its value can be read.
    Found,
    /// macOS answered that there is no such item. Chromium would make one.
    Missing,
    /// The key could not be read, with macOS's status, or [`NO_ANSWER`].
    Failed(i32),
}

/// The status of a [`Lookup::Failed`] that macOS never answered.
pub const NO_ANSWER: i32 = 0;

/// Why Chromium must not start yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The key can't be read now. It may still be there, so nothing is lost.
    Unreachable,
    /// The key is gone, and this profile has data only it opens.
    Lost,
}

/// What the human chose when told of a [`Problem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Look the key up again.
    TryAgain,
    /// Start with a new key and sign in again. Only for [`Problem::Lost`], and the only
    /// way Chromium makes a key over a profile that used one.
    CarryOn,
    /// Leave the profile as it is.
    Quit,
}

/// What stops Chromium from starting, if anything. `used` says whether this profile's
/// data was ever under the real key.
#[must_use]
pub fn problem(lookup: Lookup, used: bool) -> Option<Problem> {
    match (lookup, used) {
        (Lookup::Found, _) | (Lookup::Missing, false) => None,
        (Lookup::Missing, true) => Some(Problem::Lost),
        (Lookup::Failed(_), _) => Some(Problem::Unreachable),
    }
}

/// How long to wait before each further lookup, when one finds a problem. macOS may
/// only be slow to bring the Keychain up, so the human is not told at the first miss.
pub(crate) const RETRY: [Duration; 4] = [
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_millis(600),
    Duration::from_millis(1000),
];

/// Looks up until there is no problem or the waits in [`RETRY`] run out. Returns the
/// last lookup.
pub(crate) fn look(
    used: bool,
    mut lookup: impl FnMut() -> Lookup,
    mut wait: impl FnMut(Duration),
) -> Lookup {
    let mut found = lookup();
    for pause in RETRY {
        if problem(found, used).is_none() {
            break;
        }
        wait(pause);
        found = lookup();
    }
    found
}

/// Whether Chromium may start: asks the human about each problem until there is none,
/// they carry on without the old key, or they quit. Only a lost key can be carried on
/// without. Starting with one that is out of reach would delete the human's cookies.
pub fn may_start(
    mut check: impl FnMut() -> Option<Problem>,
    mut ask: impl FnMut(Problem) -> Answer,
) -> bool {
    loop {
        let Some(problem) = check() else {
            return true;
        };
        match (ask(problem), problem) {
            (Answer::Quit, _) => return false,
            (Answer::CarryOn, Problem::Lost) => return true,
            (Answer::TryAgain, _) | (Answer::CarryOn, Problem::Unreachable) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `errSecNotAvailable`.
    const FAILED: Lookup = Lookup::Failed(-25291);

    #[test]
    fn a_key_that_reads_starts() {
        assert_eq!(problem(Lookup::Found, true), None);
        // The marker could not be written last time, or was not yet.
        assert_eq!(problem(Lookup::Found, false), None);
    }

    #[test]
    fn a_new_profile_or_one_from_the_mock_keychain_makes_its_key() {
        assert_eq!(problem(Lookup::Missing, false), None);
    }

    #[test]
    fn a_missing_key_with_data_under_it_is_lost() {
        assert_eq!(problem(Lookup::Missing, true), Some(Problem::Lost));
    }

    #[test]
    fn a_failed_lookup_never_starts() {
        for lookup in [FAILED, Lookup::Failed(NO_ANSWER)] {
            assert_eq!(problem(lookup, true), Some(Problem::Unreachable));
            assert_eq!(problem(lookup, false), Some(Problem::Unreachable));
        }
    }

    /// Runs [`look`] over `answers`, the last one repeating. Returns the result and how
    /// many times it waited.
    fn looked(used: bool, answers: &[Lookup]) -> (Lookup, usize) {
        let mut at = 0;
        let mut waits = 0;
        let found = look(
            used,
            || {
                let answer = answers[at.min(answers.len() - 1)];
                at += 1;
                answer
            },
            |_| waits += 1,
        );
        (found, waits)
    }

    #[test]
    fn looks_once_when_all_is_well() {
        assert_eq!(looked(true, &[Lookup::Found]), (Lookup::Found, 0));
        assert_eq!(looked(false, &[Lookup::Missing]), (Lookup::Missing, 0));
    }

    #[test]
    fn a_short_failure_is_never_shown() {
        let answers = [FAILED, FAILED, Lookup::Found];
        assert_eq!(looked(true, &answers), (Lookup::Found, 2));
        let answers = [Lookup::Missing, Lookup::Found];
        assert_eq!(looked(true, &answers), (Lookup::Found, 1));
    }

    #[test]
    fn gives_up_after_a_short_moment() {
        assert_eq!(looked(true, &[FAILED]), (FAILED, RETRY.len()));
        assert!(RETRY.iter().sum::<Duration>() <= Duration::from_secs(2));
    }

    /// Runs [`may_start`] and returns its result and what the human was asked.
    fn started(problems: &[Option<Problem>], answers: &[Answer]) -> (bool, Vec<Problem>) {
        let mut problems = problems.iter().copied();
        let mut answers = answers.iter().copied();
        let mut asked = Vec::new();
        let go = may_start(
            || problems.next().expect("checked too often"),
            |problem| {
                asked.push(problem);
                answers.next().expect("asked too often")
            },
        );
        (go, asked)
    }

    #[test]
    fn asks_nothing_without_a_problem() {
        assert_eq!(started(&[None], &[]), (true, vec![]));
    }

    #[test]
    fn trying_again_starts_once_the_key_is_back() {
        let gone = Some(Problem::Unreachable);
        assert_eq!(
            started(&[gone, gone, None], &[Answer::TryAgain, Answer::TryAgain]),
            (true, vec![Problem::Unreachable; 2])
        );
    }

    #[test]
    fn quitting_never_starts() {
        for problem in [Problem::Unreachable, Problem::Lost] {
            assert_eq!(
                started(&[Some(problem)], &[Answer::Quit]),
                (false, vec![problem])
            );
        }
    }

    #[test]
    fn trying_again_starts_once_the_key_arrives_from_icloud() {
        let lost = Some(Problem::Lost);
        assert_eq!(
            started(&[lost, lost, None], &[Answer::TryAgain, Answer::TryAgain]),
            (true, vec![Problem::Lost; 2])
        );
    }

    /// While the profile holds data under a key that is missing, the key may be on its
    /// way. Whatever the human answers, Chromium starts on a missing key, and so makes a
    /// new one, only after they chose a new key.
    #[test]
    fn no_new_key_over_the_profiles_data_unless_the_human_chose_one() {
        let choices = [Answer::TryAgain, Answer::CarryOn, Answer::Quit];
        let mut runs = vec![vec![]];
        for _ in 0..3 {
            runs = runs
                .into_iter()
                .flat_map(|run: Vec<Answer>| {
                    choices.iter().map(move |&choice| {
                        let mut next = run.clone();
                        next.push(choice);
                        next
                    })
                })
                .collect();
        }
        for answers in runs {
            let mut given = answers.iter().copied();
            let mut chosen = Vec::new();
            let go = may_start(
                || problem(Lookup::Missing, true),
                |_| {
                    let answer = given.next().unwrap_or(Answer::Quit);
                    chosen.push(answer);
                    answer
                },
            );
            assert_eq!(go, chosen.last() == Some(&Answer::CarryOn), "{answers:?}");
        }
        assert_eq!(problem(Lookup::Missing, true), Some(Problem::Lost));
    }

    #[test]
    fn only_a_lost_key_can_be_carried_on_without() {
        assert_eq!(
            started(&[Some(Problem::Lost)], &[Answer::CarryOn]),
            (true, vec![Problem::Lost])
        );
        let gone = Some(Problem::Unreachable);
        assert_eq!(
            started(&[gone, gone], &[Answer::CarryOn, Answer::Quit]),
            (false, vec![Problem::Unreachable; 2])
        );
    }
}
