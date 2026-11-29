//! What a run's tokens cost, by kind: fresh input, cache reads, cache writes, output.
//!
//! The driver reports one total. The split needs the model's prices, which are listed
//! here per million tokens. Cache writes cost 1.25 times input for the five minute
//! lifetime and twice input for the hour. A model not listed gets no split.

use serde::{Deserialize, Serialize};

use super::usage::Usage;

/// A model's prices in USD per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Price {
    input: f64,
    output: f64,
    cache_read: f64,
}

/// Prices by model ID prefix. Longer prefixes first, so `claude-opus-5-5` never
/// matches a shorter ID's row.
const PRICES: &[(&str, Price)] = &[
    (
        "claude-opus-5-5",
        Price {
            input: 4.0,
            output: 20.0,
            cache_read: 0.20,
        },
    ),
    (
        "claude-sonnet-5-5",
        Price {
            input: 2.0,
            output: 10.0,
            cache_read: 0.10,
        },
    ),
    (
        "claude-fable-5-2",
        Price {
            input: 8.0,
            output: 40.0,
            cache_read: 0.20,
        },
    ),
];

fn price(model: &str) -> Option<Price> {
    PRICES
        .iter()
        .find(|(id, _)| model.starts_with(id))
        .map(|(_, p)| *p)
}

/// A cost in USD, by kind of token.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CostSplit {
    /// Uncached input.
    pub fresh: f64,
    /// Cache reads.
    pub cache_read: f64,
    /// Cache writes, both lifetimes.
    pub cache_write: f64,
    /// Output.
    pub output: f64,
}

impl CostSplit {
    /// The split for this usage on this model, or `None` for a model without prices.
    pub fn of(usage: &Usage, model: &str) -> Option<Self> {
        let p = price(model)?;
        let m = |tokens: u64, per_million: f64| tokens as f64 * per_million / 1e6;
        let write_5m = usage.cache_write.saturating_sub(usage.cache_write_1h);
        Some(Self {
            fresh: m(usage.fresh, p.input),
            cache_read: m(usage.cache_read, p.cache_read),
            cache_write: m(write_5m, p.input * 1.25) + m(usage.cache_write_1h, p.input * 2.0),
            output: m(usage.output, p.output),
        })
    }

    /// The sum of every kind.
    pub fn total(&self) -> f64 {
        self.fresh + self.cache_read + self.cache_write + self.output
    }

    /// Adds another split to this one.
    pub fn add(&mut self, other: &Self) {
        self.fresh += other.fresh;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_cost_the_driver_reported() {
        // The main model's usage and cost from a recorded Opus 5.5 run.
        let usage = Usage {
            fresh: 8,
            cache_read: 25_818,
            cache_write: 10_201,
            cache_write_1h: 10_201,
            output: 182,
        };
        let split = CostSplit::of(&usage, "claude-opus-5-5").unwrap_or_default();
        assert!((split.total() - 0.090_443_6).abs() < 1e-9);
        assert!(split.cache_write > split.cache_read);
    }

    #[test]
    fn unknown_models_get_no_split() {
        assert_eq!(
            CostSplit::of(&Usage::default(), "deepseek-v4.1-flash"),
            None
        );
        assert!(CostSplit::of(&Usage::default(), "claude-opus-5-5[1m]").is_some());
    }
}
