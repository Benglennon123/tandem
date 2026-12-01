//! The tabs given at launch after the first, opened all at once or paced.
//!
//! The memory benchmark paces them with `TANDEM_LAUNCH_TAB_GAP_MS`, so each tab is
//! on screen for a while, as when a person opens them one by one, with longer
//! pauses where it measures. Other browsers get the same pacing over DevTools.

use std::time::Duration;

use tandem_engine_cef::embed::post_to_ui;

use super::open_urls;

/// Opens `urls` as [`open_urls`] does. With `TANDEM_LAUNCH_TAB_GAP_MS` set, waits
/// before each tab: a list such as `5000,5000,65000` gives each tab its own wait,
/// and the last one repeats. Without it they all open at once.
pub(crate) fn open_launch_urls(urls: Vec<String>) {
    let gaps = std::env::var("TANDEM_LAUNCH_TAB_GAP_MS")
        .ok()
        .and_then(|value| parse_gaps(&value));
    let Some(gaps) = gaps else {
        open_urls(&urls);
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("tandem-launch-tabs".to_owned())
        .spawn(move || {
            for (i, url) in urls.into_iter().enumerate() {
                std::thread::sleep(gap(&gaps, i));
                if !post_to_ui(move || open_urls(&[url])) {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "launch tabs will not open");
    }
}

/// The waits in a gap list, in milliseconds and comma separated. `None` when
/// it is empty, holds anything else, or every wait is zero.
fn parse_gaps(value: &str) -> Option<Vec<Duration>> {
    let gaps = value
        .split(',')
        .map(|ms| ms.trim().parse::<u64>().ok().map(Duration::from_millis))
        .collect::<Option<Vec<_>>>()?;
    gaps.iter().any(|g| !g.is_zero()).then_some(gaps)
}

/// The wait before the `i`th tab. The last gap repeats.
fn gap(gaps: &[Duration], i: usize) -> Duration {
    gaps.get(i)
        .or_else(|| gaps.last())
        .copied()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_gap_paces_every_tab() {
        let gaps = parse_gaps("2000");
        assert_eq!(gaps, Some(vec![Duration::from_secs(2)]));
        let gaps = gaps.unwrap_or_default();
        assert_eq!(gap(&gaps, 0), Duration::from_secs(2));
        assert_eq!(gap(&gaps, 9), Duration::from_secs(2));
    }

    #[test]
    fn a_list_gives_each_tab_its_wait_and_the_last_repeats() {
        let gaps = parse_gaps("5000, 65000,5000").unwrap_or_default();
        assert_eq!(gap(&gaps, 1), Duration::from_secs(65));
        assert_eq!(gap(&gaps, 2), Duration::from_secs(5));
        assert_eq!(gap(&gaps, 7), Duration::from_secs(5));
    }

    #[test]
    fn bad_or_zero_gaps_open_everything_at_once() {
        assert_eq!(parse_gaps(""), None);
        assert_eq!(parse_gaps("0"), None);
        assert_eq!(parse_gaps("10,x"), None);
    }
}
