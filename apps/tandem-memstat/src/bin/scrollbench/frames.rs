//! Reads the scroll probe's frames and measures how smoothly a scroll moved.
//!
//! The probe sends each frame as its time since the frame before, in hundredths
//! of a millisecond, negative where the page had not moved. What the eye sees is
//! the gap between one new position and the next, so every measure here is made
//! from those gaps.

use serde::{Deserialize, Serialize};

/// One frame the page drew.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    /// Milliseconds since the frame before.
    pub(crate) ms: f64,
    /// Whether the page showed a new position.
    pub(crate) moved: bool,
}

/// The frames in the probe's text, skipping anything that is not a number.
pub(crate) fn parse(text: &str) -> Vec<Frame> {
    text.split(',')
        .filter_map(|s| s.trim().parse::<i64>().ok())
        .filter(|v| *v != 0)
        .map(|v| Frame {
            // Hundredths of a millisecond fit an f64 exactly.
            #[allow(clippy::cast_precision_loss)]
            ms: v.unsigned_abs() as f64 / 100.0,
            moved: v > 0,
        })
        .collect()
}

/// The median time between frames, in ms. `None` without frames.
pub(crate) fn median_interval(frames: &[Frame]) -> Option<f64> {
    median(frames.iter().map(|f| f.ms).collect())
}

/// The time from each new position to the next, in ms. Time before the first
/// new position is left out, as the probe trims it.
pub(crate) fn gaps(frames: &[Frame]) -> Vec<f64> {
    let mut gaps = Vec::new();
    let mut gap = 0.0;
    for frame in frames {
        gap += frame.ms;
        if frame.moved {
            gaps.push(gap);
            gap = 0.0;
        }
    }
    gaps
}

/// How smoothly a scroll moved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Smoothness {
    /// Seconds of motion measured.
    pub(crate) secs: f64,
    /// New positions shown a second.
    pub(crate) fps: f64,
    /// The display's refreshes that showed no new position, in percent. A
    /// browser drawing at 60 Hz on a 120 Hz display misses half.
    pub(crate) missed_pct: f64,
    /// Gaps longer than one and a half of the browser's own frames, a second:
    /// stutter beyond the rate it draws at.
    pub(crate) hitches_per_sec: f64,
    /// The 99th percentile gap, in ms.
    pub(crate) p99_gap_ms: f64,
    /// The longest gap, in ms.
    pub(crate) worst_gap_ms: f64,
}

/// How smoothly `gaps` moved on a display refreshing every `display_ms`, for a
/// browser that draws every `own_ms` when idle. `None` without gaps.
pub(crate) fn smoothness(gaps: &[f64], display_ms: f64, own_ms: f64) -> Option<Smoothness> {
    let secs = gaps.iter().sum::<f64>() / 1000.0;
    if gaps.is_empty() || secs <= 0.0 || display_ms <= 0.0 {
        return None;
    }
    let shown = count(gaps.len());
    let refreshes = (secs * 1000.0 / display_ms).round().max(shown);
    let hitches = count(gaps.iter().filter(|g| **g > own_ms * 1.5).count());
    let mut sorted = gaps.to_vec();
    sorted.sort_by(f64::total_cmp);
    Some(Smoothness {
        secs,
        fps: shown / secs,
        missed_pct: (refreshes - shown) / refreshes * 100.0,
        hitches_per_sec: hitches / secs,
        p99_gap_ms: percentile(&sorted, 0.99),
        worst_gap_ms: sorted.last().copied().unwrap_or_default(),
    })
}

/// The rate a frame interval gives, in Hz.
pub(crate) fn hz(interval_ms: f64) -> f64 {
    if interval_ms > 0.0 {
        1000.0 / interval_ms
    } else {
        0.0
    }
}

/// The median of `values`. `None` when empty.
pub(crate) fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => values.get(n / 2).copied(),
        _ => Some((values[n / 2 - 1] + values[n / 2]) / 2.0),
    }
}

/// The value at fraction `p` of `sorted`, nearest rank.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (p * count(sorted.len())).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = (rank as usize).clamp(1, sorted.len()) - 1;
    sorted[at]
}

#[allow(clippy::cast_precision_loss)]
fn count(n: usize) -> f64 {
    n as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context as _;

    const HZ120: f64 = 1000.0 / 120.0;

    fn even(n: usize, ms: f64) -> Vec<f64> {
        vec![ms; n]
    }

    #[test]
    fn frames_parse_with_their_motion() {
        let frames = parse("833,-834,1667,x,0");
        assert_eq!(frames.len(), 3);
        assert!((frames[0].ms - 8.33).abs() < 1e-9);
        assert!(frames[0].moved && !frames[1].moved && frames[2].moved);
        assert!(parse("").is_empty());
    }

    #[test]
    fn a_still_frame_joins_the_gap_to_the_next_new_position() {
        let frames = parse("833,-833,834,833");
        let g = gaps(&frames);
        assert_eq!(g.len(), 3);
        assert!((g[0] - 8.33).abs() < 1e-9);
        assert!((g[1] - 16.67).abs() < 1e-9);
    }

    #[test]
    fn every_refresh_shown_misses_nothing() -> anyhow::Result<()> {
        let s = smoothness(&even(360, HZ120), HZ120, HZ120).context("nothing measured")?;
        assert!((s.fps - 120.0).abs() < 0.01);
        assert!(s.missed_pct.abs() < 1e-9);
        assert!(s.hitches_per_sec.abs() < 1e-9);
        assert!((s.secs - 3.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn sixty_hz_on_a_120_hz_display_misses_half_without_hitching() -> anyhow::Result<()> {
        let sixty = 1000.0 / 60.0;
        let s = smoothness(&even(180, sixty), HZ120, sixty).context("nothing measured")?;
        assert!((s.fps - 60.0).abs() < 0.01);
        assert!((s.missed_pct - 50.0).abs() < 0.01);
        assert!(s.hitches_per_sec.abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn one_long_gap_is_a_hitch_and_the_worst() -> anyhow::Result<()> {
        let mut g = even(119, HZ120);
        g.push(50.0);
        let s = smoothness(&g, HZ120, HZ120).context("nothing measured")?;
        assert!((s.worst_gap_ms - 50.0).abs() < 1e-9);
        assert!(s.hitches_per_sec > 0.9 && s.hitches_per_sec < 1.0);
        assert!(s.missed_pct > 3.0 && s.missed_pct < 5.0);
        assert!((s.p99_gap_ms - HZ120).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn nothing_measured_is_none() {
        assert!(smoothness(&[], HZ120, HZ120).is_none());
        assert!(median_interval(&[]).is_none());
    }

    #[test]
    fn medians_and_rates() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert!((hz(HZ120) - 120.0).abs() < 1e-9);
        assert!(hz(0.0).abs() < 1e-9);
    }
}
