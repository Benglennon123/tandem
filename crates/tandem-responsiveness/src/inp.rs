//! Interaction to next paint for one page view, as Chrome's web-vitals library
//! computes it.
//!
//! An interaction is one tap, click or key press. Its duration runs from the input
//! to the next frame painted after its handlers ran: the longest of the events in
//! it. A page's INP is its slowest interaction, ignoring one for every 50, so a
//! single outlier on a busy page does not count.
//!
//! Chromium reports only events of at least [`SHORTEST`]. The page also counts every
//! interaction, so the ones it did not report are known to be shorter.

/// The shortest event Chromium's Event Timing reports, in milliseconds.
pub const SHORTEST: u32 = 16;

/// The page's INP in milliseconds, from the durations of the interactions Chromium
/// reported and `count`, all interactions. None with no interactions. With
/// interactions but none reported, every one was under [`SHORTEST`], which it
/// returns as the bound.
#[must_use]
pub fn inp(durations_ms: &[u32], count: u32) -> Option<u32> {
    let count = usize::try_from(count)
        .unwrap_or(usize::MAX)
        .max(durations_ms.len());
    if count == 0 {
        return None;
    }
    let mut sorted = durations_ms.to_vec();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    Some(sorted.get(count / 50).copied().unwrap_or(SHORTEST))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_interactions_has_no_inp() {
        assert_eq!(inp(&[], 0), None);
    }

    #[test]
    fn unreported_interactions_were_short() {
        assert_eq!(inp(&[], 3), Some(SHORTEST));
        // 100 interactions, two reported: skipping two leaves only short ones.
        assert_eq!(inp(&[300, 90], 100), Some(SHORTEST));
        assert_eq!(inp(&[300, 90], 60), Some(90));
    }

    #[test]
    fn under_fifty_interactions_takes_the_slowest() {
        assert_eq!(inp(&[24, 180, 40], 3), Some(180));
        let many: Vec<u32> = (1..=49).collect();
        assert_eq!(inp(&many, 49), Some(49));
    }

    #[test]
    fn one_outlier_per_fifty_is_ignored() {
        let mut many = vec![30; 60];
        many[7] = 900;
        assert_eq!(inp(&many, 60), Some(30));
        many[8] = 400;
        assert_eq!(inp(&many, 60), Some(400));
    }
}
