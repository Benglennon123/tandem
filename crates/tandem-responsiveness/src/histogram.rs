//! A small log-linear histogram of durations, so a day of events takes a few
//! hundred numbers, not one per event.
//!
//! Values are microseconds. Up to 32 µs each value has its own bucket. Above that,
//! each power of two splits into 32 buckets, so a percentile is within about 3% of
//! the true value. The maximum is kept exactly. Histograms merge by adding counts,
//! so a report can sum any number of them.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::micros;

/// Bits of each value kept below its leading bit: 2^5 = 32 buckets per octave.
const SUB_BITS: u32 = 5;
const SUB: u64 = 1 << SUB_BITS;

/// Counts of durations by bucket.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Histogram {
    /// How many values.
    pub count: u64,
    /// The largest value, in microseconds.
    pub max_us: u64,
    /// The sum of every value, in microseconds.
    pub sum_us: u64,
    /// Counts by bucket index. Only buckets with values are kept.
    buckets: BTreeMap<u16, u64>,
}

impl Histogram {
    /// Counts `d`.
    pub fn record(&mut self, d: Duration) {
        self.record_us(micros(d));
    }

    /// Counts a value of `us` microseconds.
    pub fn record_us(&mut self, us: u64) {
        self.count += 1;
        self.max_us = self.max_us.max(us);
        self.sum_us = self.sum_us.saturating_add(us);
        *self.buckets.entry(bucket(us)).or_default() += 1;
    }

    /// Adds `other`'s values to this one.
    pub fn merge(&mut self, other: &Histogram) {
        self.count += other.count;
        self.max_us = self.max_us.max(other.max_us);
        self.sum_us = self.sum_us.saturating_add(other.sum_us);
        for (&b, &n) in &other.buckets {
            *self.buckets.entry(b).or_default() += n;
        }
    }

    /// Whether nothing was counted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The `pct` percentile in microseconds, by nearest rank. The middle of its
    /// bucket, never above the maximum, and the maximum itself for the last rank.
    /// Zero when empty.
    #[must_use]
    pub fn percentile_us(&self, pct: u32) -> u64 {
        if self.count == 0 {
            return 0;
        }
        let rank = (self.count * u64::from(pct.min(100))).div_ceil(100).max(1);
        if rank == self.count {
            return self.max_us;
        }
        let mut seen = 0;
        for (&b, &n) in &self.buckets {
            seen += n;
            if seen >= rank {
                let (low, width) = bounds(b);
                return (low + width / 2).min(self.max_us);
            }
        }
        self.max_us
    }

    /// The `pct` percentile in whole milliseconds, rounded.
    #[must_use]
    pub fn percentile_ms(&self, pct: u32) -> u64 {
        (self.percentile_us(pct) + 500) / 1000
    }

    /// How many values were at or under `limit`, counting a bucket only once its
    /// whole range is under the limit. Never more than the true count.
    #[must_use]
    pub fn at_most(&self, limit: Duration) -> u64 {
        let limit = micros(limit);
        self.buckets
            .iter()
            .filter(|&(&b, _)| {
                let (low, width) = bounds(b);
                low + width - 1 <= limit
            })
            .map(|(_, &n)| n)
            .sum()
    }
}

/// The bucket for `us`.
fn bucket(us: u64) -> u16 {
    if us < SUB {
        // Under 32, a value is its own bucket.
        #[allow(clippy::cast_possible_truncation)]
        return us as u16;
    }
    let top = 63 - us.leading_zeros();
    let shift = top - SUB_BITS;
    let sub = (us >> shift) & (SUB - 1);
    // At most (63 - 4) * 32 + 31, which fits a u16.
    #[allow(clippy::cast_possible_truncation)]
    let index = (u64::from(top - SUB_BITS + 1) * SUB + sub) as u16;
    index
}

/// The lowest value of bucket `b` and how many values it spans.
fn bounds(b: u16) -> (u64, u64) {
    let b = u64::from(b);
    if b < SUB {
        return (b, 1);
    }
    let octave = b / SUB - 1;
    let sub = b % SUB;
    let width = 1u64 << octave;
    ((SUB + sub) << octave, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_values_are_exact() {
        for us in 0..32 {
            assert_eq!(bounds(bucket(us)), (us, 1));
        }
    }

    #[test]
    fn every_value_falls_inside_its_bucket() {
        for us in [
            32,
            33,
            63,
            64,
            100,
            1000,
            8333,
            50_000,
            1_000_000,
            u64::MAX / 2,
        ] {
            let (low, width) = bounds(bucket(us));
            assert!(low <= us && us < low + width, "{us} not in {low}+{width}");
            assert!(width * 32 <= low.max(32), "{us}: bucket too wide");
        }
    }

    #[test]
    fn percentiles_are_close_to_the_true_value() {
        let mut h = Histogram::default();
        for ms in 1..=100 {
            h.record(Duration::from_millis(ms));
        }
        assert_eq!(h.count, 100);
        assert_eq!(h.max_us, 100_000);
        let p50 = h.percentile_us(50);
        assert!((48_500..=51_500).contains(&p50), "p50 {p50}");
        let p95 = h.percentile_us(95);
        assert!((92_000..=98_000).contains(&p95), "p95 {p95}");
        assert_eq!(h.percentile_us(100), 100_000);
        assert_eq!(h.sum_us, 5_050_000);
    }

    #[test]
    fn an_empty_histogram_reads_zero() {
        let h = Histogram::default();
        assert_eq!(h.percentile_us(95), 0);
        assert!(h.is_empty());
    }

    #[test]
    fn merging_adds_counts() {
        let mut a = Histogram::default();
        let mut b = Histogram::default();
        a.record(Duration::from_millis(5));
        b.record(Duration::from_millis(500));
        b.record(Duration::from_millis(500));
        a.merge(&b);
        assert_eq!(a.count, 3);
        assert_eq!(a.max_us, 500_000);
        assert!(a.percentile_ms(50) >= 490);
        assert!(a.percentile_ms(10) <= 6);
    }

    #[test]
    fn at_most_never_overcounts() {
        let mut h = Histogram::default();
        h.record(Duration::from_millis(10));
        h.record(Duration::from_millis(49));
        h.record(Duration::from_micros(50_400));
        h.record(Duration::from_millis(80));
        let under = h.at_most(Duration::from_millis(50));
        assert!(under <= 2, "{under}");
        assert!(under >= 1, "{under}");
    }

    #[test]
    fn it_round_trips_through_json() -> Result<(), serde_json::Error> {
        let mut h = Histogram::default();
        h.record(Duration::from_millis(3));
        h.record(Duration::from_millis(300));
        let back: Histogram = serde_json::from_str(&serde_json::to_string(&h)?)?;
        assert_eq!(back, h);
        Ok(())
    }
}
