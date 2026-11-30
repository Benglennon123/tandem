//! The release protocol: what a release run measures and how it is judged, fixed in
//! `bench/release/protocol.toml` before the run and kept in its results.

use std::path::Path;

use clap::ValueEnum as _;
use serde::{Deserialize, Serialize};

use crate::error::AgentbenchError;
use crate::run::harness::Harness;

/// The protocol file, as committed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protocol {
    /// Bumped on every change.
    pub version: u32,
    /// The model every harness runs on.
    pub model: String,
    /// The harness the claims are about.
    pub subject: String,
    /// Every harness, the subject among them.
    pub harnesses: Vec<String>,
    /// The tasks, by ID.
    pub tasks: Vec<String>,
    /// The tag of the tasks never used for tuning.
    pub holdout_tag: String,
    /// Runs per task and harness.
    pub runs: u32,
    /// Seeds the run order and the bootstrap.
    pub seed: u64,
    /// The family-wise error rate for the claims.
    pub alpha: f64,
    /// How far the subject's pass rate may fall below another's and count as no worse.
    pub pass_margin: f64,
    /// Bootstrap resamples per interval.
    pub resamples: u32,
}

impl Protocol {
    /// Reads and checks a protocol file.
    pub fn load(path: &Path) -> Result<Self, AgentbenchError> {
        let text = std::fs::read_to_string(path).map_err(|source| AgentbenchError::Io {
            path: path.to_owned(),
            source,
        })?;
        let protocol: Self = toml::from_str(&text).map_err(|e| AgentbenchError::Parse {
            path: path.to_owned(),
            source: Box::new(e),
        })?;
        protocol
            .check()
            .map_err(|reason| AgentbenchError::Invalid {
                path: path.to_owned(),
                reason,
            })?;
        Ok(protocol)
    }

    /// Why the protocol cannot be run, if it cannot.
    pub fn check(&self) -> Result<(), String> {
        self.harness_list()?;
        if !self.harnesses.contains(&self.subject) {
            return Err(format!("the subject {} is not a harness", self.subject));
        }
        if self.harnesses.len() < 2 {
            return Err("it needs a harness to compare the subject with".to_owned());
        }
        if self.tasks.is_empty() {
            return Err("it names no task".to_owned());
        }
        let mut ids = self.tasks.clone();
        ids.sort();
        ids.dedup();
        if ids.len() != self.tasks.len() {
            return Err("a task is listed twice".to_owned());
        }
        if self.runs < 2 {
            return Err("runs must be 2 or more, to see run to run noise".to_owned());
        }
        if !(self.alpha > 0.0 && self.alpha < 0.5) {
            return Err("alpha must be between 0 and 0.5".to_owned());
        }
        if !(0.0..0.5).contains(&self.pass_margin) {
            return Err("pass_margin must be from 0 to below 0.5".to_owned());
        }
        if self.resamples < 1000 {
            return Err("resamples must be 1000 or more".to_owned());
        }
        Ok(())
    }

    /// The harnesses, in the file's order.
    pub fn harness_list(&self) -> Result<Vec<Harness>, String> {
        self.harnesses
            .iter()
            .map(|name| Harness::from_str(name, true).map_err(|_| format!("no harness {name}")))
            .collect()
    }

    /// The harnesses compared with the subject, in the file's order.
    pub fn others(&self) -> impl Iterator<Item = &str> {
        self.harnesses
            .iter()
            .map(String::as_str)
            .filter(|h| *h != self.subject)
    }

    /// The confidence level of each comparison's interval: the error rate split evenly
    /// over the comparisons (Bonferroni), so every claim holds together at `alpha`.
    pub fn level(&self) -> f64 {
        1.0 - self.alpha / self.others().count().max(1) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The committed protocol.
    pub(crate) fn committed() -> Protocol {
        Protocol::load(&crate::bench_dir().join("release/protocol.toml")).expect("protocol")
    }

    #[test]
    fn the_committed_protocol_is_valid_and_names_real_tasks() {
        let p = committed();
        let tasks = crate::task::load_dir(&crate::bench_dir().join("tasks")).expect("tasks");
        for id in &p.tasks {
            assert!(tasks.iter().any(|t| &t.id == id), "no task {id}");
        }
        assert_eq!(p.harness_list().expect("harnesses").len(), 4);
        assert!((p.level() - (1.0 - 0.05 / 3.0)).abs() < 1e-12);
    }

    #[test]
    fn a_bad_protocol_says_why() {
        let mut p = committed();
        p.runs = 1;
        assert!(p.check().is_err());
        let mut p = committed();
        p.subject = "nobody".to_owned();
        assert!(p.check().is_err());
        let mut p = committed();
        p.harnesses.push("lynx".to_owned());
        assert!(p.check().is_err());
    }
}
