//! What a suite runs, in what order, and whether an earlier results file may be
//! finished by it.

use super::Suite;
use super::harness::Harness;
use super::results::Results;
use crate::error::AgentbenchError;

/// One planned task run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// The harness.
    pub harness: Harness,
    /// The task, by its index in the suite's tasks.
    pub task: usize,
    /// The repeat, from 1.
    pub attempt: u32,
}

impl Suite {
    /// The runs in order.
    pub fn cells(&self) -> Vec<Cell> {
        if let Some(order) = &self.order {
            return order.clone();
        }
        self.harnesses
            .iter()
            .flat_map(|&harness| {
                (0..self.tasks.len()).flat_map(move |task| {
                    (1..=self.repeats).map(move |attempt| Cell {
                        harness,
                        task,
                        attempt,
                    })
                })
            })
            .collect()
    }
}

/// A results file to finish, if this suite may: the same driver, build, model, harness
/// versions and protocol, so the runs before and after measure the same thing.
pub(crate) fn resumable(mut prior: Results, now: &Results) -> Result<Results, AgentbenchError> {
    let versions = |r: &Results| {
        r.harnesses
            .iter()
            .map(|h| (h.name.clone(), h.version.clone()))
            .collect::<Vec<_>>()
    };
    let differs = [
        ("driver", prior.driver != now.driver),
        ("build", prior.build != now.build),
        ("model", prior.model != now.model),
        ("harness versions", versions(&prior) != versions(now)),
        ("protocol", prior.protocol != now.protocol),
    ];
    if let Some((what, _)) = differs.iter().find(|(_, d)| *d) {
        return Err(AgentbenchError::Runner(format!(
            "cannot resume {}: its {what} differs from this run's",
            prior.started
        )));
    }
    prior.stopped = None;
    Ok(prior)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::release::analysis::tests::{protocol, results};

    #[test]
    fn resumes_only_the_same_setup() {
        let p = protocol();
        let mut prior = results(&p, 0.8, "abc");
        prior.stopped = Some("limit".to_owned());
        let now = results(&p, 0.8, "abc");
        assert!(resumable(prior.clone(), &now).unwrap().stopped.is_none());
        let other_build = results(&p, 0.8, "def");
        assert!(resumable(prior.clone(), &other_build).is_err());
        let mut other_protocol = now.clone();
        other_protocol.protocol.as_mut().unwrap().runs = 5;
        assert!(resumable(prior, &other_protocol).is_err());
    }
}
