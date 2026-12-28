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
        "claude-sonnet-5-6",
        Price {
            input: 2.0,
            output: 10.0,
            cache_read: 0.10,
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

/// What one more token of each kind cost on a run, in USD: its cost split over its
/// usage. A cache write blends the two lifetimes as the run used them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rates {
    /// Per token written to the cache.
    pub cache_write: f64,
    /// Per token read from the cache.
    pub cache_read: f64,
    /// Per output token.
    pub output: f64,
}

impl Rates {
    /// The rates a run paid. A kind the run never used costs 0.
    pub fn of(usage: &Usage, split: &CostSplit) -> Self {
        let per = |usd: f64, tokens: u64| {
            if tokens == 0 {
                0.0
            } else {
                usd / tokens as f64
            }
        };
        Self {
            cache_write: per(split.cache_write, usage.cache_write),
            cache_read: per(split.cache_read, usage.cache_read),
            output: per(split.output, usage.output),
        }
    }

    /// What `tokens` of new context cost when first sent in turn `sent` of `turns`: one
    /// cache write, then a cache read on every later turn. 0 when never sent.
    pub fn context(&self, tokens: u64, sent: usize, turns: usize) -> f64 {
        if sent >= turns {
            return 0.0;
        }
        let later = (turns - 1 - sent) as f64;
        tokens as f64 * (self.cache_write + self.cache_read * later)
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
    fn rates_price_new_context_once_then_per_read() {
        let usage = Usage {
            cache_read: 1000,
            cache_write: 100,
            output: 10,
            ..Usage::default()
        };
        let split = CostSplit {
            cache_read: 0.2,
            cache_write: 0.8,
            output: 0.2,
            ..CostSplit::default()
        };
        let r = Rates::of(&usage, &split);
        assert_eq!(
            (r.cache_read, r.cache_write, r.output),
            (0.0002, 0.008, 0.02)
        );
        // Written in turn 1 of 4, read in turns 2 and 3.
        assert!((r.context(10, 1, 4) - 10.0 * (0.008 + 2.0 * 0.0002)).abs() < 1e-12);
        assert_eq!(r.context(10, 4, 4), 0.0);
        assert_eq!(Rates::of(&Usage::default(), &split).output, 0.0);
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
