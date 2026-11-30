//! The release benchmark's statistics: a seeded generator, a shuffle, and a two-level
//! bootstrap over tasks and their runs. Pure, so the same file always gives the same
//! intervals.

/// A small seeded generator, SplitMix64. Not for secrets, only for a repeatable order
/// and repeatable resamples.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// A generator from a seed.
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`, which must be above 0.
    pub fn below(&mut self, n: usize) -> usize {
        // Multiply-shift: no modulo bias worth counting at these sizes.
        ((u128::from(self.next_u64()) * n as u128) >> 64) as usize
    }
}

/// Shuffles in place, Fisher-Yates.
pub fn shuffle<T>(rng: &mut Rng, items: &mut [T]) {
    for i in (1..items.len()).rev() {
        let j = rng.below(i + 1);
        items.swap(i, j);
    }
}

/// An estimate and its interval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    /// The estimate from the data as measured.
    pub estimate: f64,
    /// The interval's low end.
    pub low: f64,
    /// The interval's high end.
    pub high: f64,
}

impl Interval {
    /// The same interval through `f`, which must keep order, such as `exp`.
    pub fn map(self, f: impl Fn(f64) -> f64) -> Self {
        Self {
            estimate: f(self.estimate),
            low: f(self.low),
            high: f(self.high),
        }
    }
}

/// One task's measurements on the subject and on the harness it is compared with.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// The subject's runs.
    pub subject: Vec<f64>,
    /// The other harness's runs.
    pub other: Vec<f64>,
}

/// The mean of a slice, 0 when empty.
pub fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

/// The mean over tasks of `per_task`, with a percentile interval at `level` from a
/// two-level bootstrap: resample the tasks, then each task's runs on each side. Tasks
/// stand for the kind of work, runs for the model's run to run noise, so the interval
/// carries both. Every pair needs at least one run on each side.
pub fn bootstrap(
    pairs: &[Pair],
    per_task: impl Fn(&[f64], &[f64]) -> f64,
    resamples: u32,
    level: f64,
    seed: u64,
) -> Interval {
    let estimate = mean(
        &pairs
            .iter()
            .map(|p| per_task(&p.subject, &p.other))
            .collect::<Vec<_>>(),
    );
    if pairs.is_empty() || resamples == 0 {
        return Interval {
            estimate,
            low: estimate,
            high: estimate,
        };
    }
    let mut rng = Rng::new(seed);
    let mut stats = Vec::with_capacity(resamples as usize);
    let (mut s, mut o, mut tasks) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..resamples {
        tasks.clear();
        for _ in 0..pairs.len() {
            let pair = &pairs[rng.below(pairs.len())];
            resample(&mut rng, &pair.subject, &mut s);
            resample(&mut rng, &pair.other, &mut o);
            tasks.push(per_task(&s, &o));
        }
        stats.push(mean(&tasks));
    }
    stats.sort_by(f64::total_cmp);
    let tail = (1.0 - level) / 2.0;
    Interval {
        estimate,
        low: quantile(&stats, tail),
        high: quantile(&stats, 1.0 - tail),
    }
}

/// Fills `out` with `from.len()` draws from `from`, with replacement.
fn resample(rng: &mut Rng, from: &[f64], out: &mut Vec<f64>) {
    out.clear();
    out.extend((0..from.len()).map(|_| from[rng.below(from.len())]));
}

/// The `p` quantile of sorted values, by the nearest rank.
fn quantile(sorted: &[f64], p: f64) -> f64 {
    let i = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

/// The log of the ratio of the two sides' mean costs, the per-task statistic for cost.
pub fn log_ratio(subject: &[f64], other: &[f64]) -> f64 {
    (mean(subject) / mean(other)).ln()
}

/// The difference of the two sides' means, the per-task statistic for pass rate.
pub fn difference(subject: &[f64], other: &[f64]) -> f64 {
    mean(subject) - mean(other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_order_and_every_item_kept() {
        let mut a: Vec<u32> = (0..20).collect();
        let mut b = a.clone();
        shuffle(&mut Rng::new(7), &mut a);
        shuffle(&mut Rng::new(7), &mut b);
        assert_eq!(a, b);
        assert_ne!(a, (0..20).collect::<Vec<_>>());
        let mut sorted = a.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn below_stays_in_range() {
        let mut rng = Rng::new(1);
        assert!((0..10_000).all(|_| rng.below(3) < 3));
    }

    fn pairs(ratio: f64, noise: f64, n: usize) -> Vec<Pair> {
        (0..n)
            .map(|i| {
                let base = 0.02 + 0.01 * (i % 5) as f64;
                let wobble = if i % 2 == 0 { 1.0 + noise } else { 1.0 - noise };
                Pair {
                    subject: vec![base * ratio * wobble, base * ratio / wobble],
                    other: vec![base, base * (1.0 + noise / 2.0)],
                }
            })
            .collect()
    }

    #[test]
    fn a_clear_saving_has_an_interval_below_one() {
        let ci = bootstrap(&pairs(0.75, 0.1, 34), log_ratio, 2000, 0.95, 3).map(f64::exp);
        assert!(ci.high < 1.0, "{ci:?}");
        assert!(ci.low < ci.estimate && ci.estimate < ci.high, "{ci:?}");
        assert!((ci.estimate - 0.74).abs() < 0.03, "{ci:?}");
    }

    #[test]
    fn no_difference_has_an_interval_across_one() {
        let ci = bootstrap(&pairs(1.0, 0.3, 34), log_ratio, 2000, 0.95, 3).map(f64::exp);
        assert!(ci.low < 1.0 && ci.high > 1.0, "{ci:?}");
    }

    #[test]
    fn the_same_inputs_give_the_same_interval() {
        let p = pairs(0.9, 0.2, 10);
        assert_eq!(
            bootstrap(&p, log_ratio, 500, 0.95, 9),
            bootstrap(&p, log_ratio, 500, 0.95, 9)
        );
    }

    #[test]
    fn pass_difference_of_equal_sides_is_zero() {
        let p = vec![
            Pair {
                subject: vec![1.0, 1.0],
                other: vec![1.0, 1.0],
            };
            5
        ];
        let ci = bootstrap(&p, difference, 200, 0.95, 1);
        assert_eq!((ci.estimate, ci.low, ci.high), (0.0, 0.0, 0.0));
    }
}
