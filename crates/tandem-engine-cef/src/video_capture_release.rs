//! Lets the video capture process exit once no page needs it.
//!
//! The first time a page enumerates media devices, Chromium starts the video capture
//! service and keeps a connection to it to hear about camera changes. That connection
//! lasts until quit, so the process, about 12 MB, never exits. With
//! `TANDEM_RELEASE_VIDEO_CAPTURE` on, the default, Chromium drops it 10 s after the last page stops
//! listening for `devicechange` and nothing captures, and the service exits 5 s later.
//! It starts again on the next enumeration. A page that only enumerated and never
//! listened does not start the timer. See "Utilities and fixed per-process cost" in
//! `docs/performance.md`.

use crate::switches::Switch;

/// Chromium's feature, with how long it waits before letting go.
const FEATURE: &str =
    "ReleaseVideoSourceProviderIfNotInUse:release_video_source_provider_timeout/10s";

/// The switches that turn the release on when `on`.
#[must_use]
pub(crate) fn switches(on: bool) -> Vec<Switch> {
    if !on {
        return Vec::new();
    }
    vec![Switch {
        name: "enable-features".to_owned(),
        value: Some(FEATURE.to_owned()),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::flags::{RELEASE_VIDEO_CAPTURE, Unset};

    #[test]
    fn the_flag_is_on_unless_set() {
        assert_eq!(RELEASE_VIDEO_CAPTURE.unset, Unset::On);
    }

    #[test]
    fn off_adds_nothing() {
        assert!(switches(false).is_empty());
    }

    #[test]
    fn on_merges_into_the_enabled_features() {
        let merged = crate::switches::for_browser(Vec::new(), switches(true));
        let enabled = merged
            .iter()
            .find(|s| s.name == "enable-features")
            .and_then(|s| s.value.as_deref())
            .unwrap_or_default();
        assert!(enabled.split(',').any(|f| f == FEATURE));
    }
}
