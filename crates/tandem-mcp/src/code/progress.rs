//! What a code mode run did before it failed.
//!
//! When a run throws or hits its time limit, nothing it built up comes back. A loop
//! that saved five of nine rows looks the same as one that saved none. The error says
//! which calls ran, by op, so the agent knows what already happened on the page.

/// The calls one run made, by op, in the order each op was first called.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    ops: Vec<(String, usize)>,
    total: usize,
}

impl Progress {
    /// Counts one call of `op`.
    pub(crate) fn record(&mut self, op: &str) {
        self.total += 1;
        match self.ops.iter_mut().find(|(name, _)| name == op) {
            Some((_, n)) => *n += 1,
            None => self.ops.push((op.to_owned(), 1)),
        }
    }

    /// The calls by op for usage telemetry, each op named from the API's own
    /// list, so nothing the script wrote is sent. Ops not on it are left out.
    pub(crate) fn by_op(&self) -> Vec<(&'static str, u32)> {
        self.ops
            .iter()
            .filter_map(|(op, n)| {
                let known = super::api::OPS.iter().find(|o| **o == op.as_str())?;
                Some((*known, u32::try_from(*n).unwrap_or(u32::MAX)))
            })
            .collect()
    }

    /// `message` with [`Progress::summary`] after it, for a run that failed.
    pub(crate) fn after(&self, message: &str) -> String {
        let ran = self.summary();
        if ran.is_empty() {
            message.to_owned()
        } else {
            format!("{message}. {ran}")
        }
    }

    /// One sentence for the end of an error, such as `It made 12 tandem calls before
    /// it stopped: navigate 2, snapshot 4, click 6.` Empty when it made none.
    pub(crate) fn summary(&self) -> String {
        if self.total == 0 {
            return String::new();
        }
        let ops: Vec<String> = self.ops.iter().map(|(op, n)| format!("{op} {n}")).collect();
        let calls = if self.total == 1 { "call" } else { "calls" };
        format!(
            "It made {} tandem {calls} before it stopped: {}.",
            self.total,
            ops.join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_each_op_in_first_use_order() {
        let mut p = Progress::default();
        assert_eq!(p.summary(), "");
        for op in [
            "navigate", "snapshot", "click", "snapshot", "click", "click",
        ] {
            p.record(op);
        }
        assert_eq!(
            p.summary(),
            "It made 6 tandem calls before it stopped: navigate 1, snapshot 2, click 3."
        );
        assert_eq!(Progress::default().after("boom"), "boom");
        let mut one = Progress::default();
        one.record("openTab");
        assert_eq!(
            one.after("openTab: no tab"),
            "openTab: no tab. It made 1 tandem call before it stopped: openTab 1."
        );
        assert_eq!(
            one.summary(),
            "It made 1 tandem call before it stopped: openTab 1."
        );
    }
}
