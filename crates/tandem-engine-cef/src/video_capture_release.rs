//! Lets the video capture process exit once no page needs it.
//!
//! The first time a page enumerates media devices, Chromium starts the video capture
//! service and keeps a connection to it to hear about camera changes. That connection
//! lasts until quit, so the process, about 12 MB, never exits. With
//! `TANDEM_RELEASE_VIDEO_CAPTURE` on, the default, Chromium drops it 10 s after the last page stops
//! listening for `devicechange` and nothing captures, and the service exits 5 s later.
//! It starts again on the next enumeration. A page that only enumerated and never
//! listened does not start the timer, unless `TANDEM_RELEASE_VIDEO_AFTER_ENUMERATION`
//! is on: then CEF patch 0018's switch starts it on each enumeration too. See
//! "Utilities and fixed per-process cost" in `docs/performance.md`.

use crate::switches::Switch;

/// Chromium's feature, with how long it waits before letting go.
const FEATURE: &str =
    "ReleaseVideoSourceProviderIfNotInUse:release_video_source_provider_timeout/10s";

/// CEF patch 0018's switch: an enumeration starts the timer too.
const AFTER_ENUMERATION: &str = "tandem-release-video-after-enumeration";

/// The switches that turn the release on when `on`, and start its timer on an
/// enumeration too when `after_enumeration`.
#[must_use]
pub(crate) fn switches(on: bool, after_enumeration: bool) -> Vec<Switch> {
    if !on {
        return Vec::new();
    }
    let mut switches = vec![Switch {
        name: "enable-features".to_owned(),
        value: Some(FEATURE.to_owned()),
    }];
    if after_enumeration {
        switches.push(Switch {
            name: AFTER_ENUMERATION.to_owned(),
            value: None,
        });
    }
    switches
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::flags::{RELEASE_VIDEO_AFTER_ENUMERATION, RELEASE_VIDEO_CAPTURE, Unset};

    #[test]
    fn the_flag_is_on_unless_set() {
        assert_eq!(RELEASE_VIDEO_CAPTURE.unset, Unset::On);
        assert_eq!(RELEASE_VIDEO_AFTER_ENUMERATION.unset, Unset::Off);
    }

    #[test]
    fn off_adds_nothing() {
        assert!(switches(false, false).is_empty());
        assert!(switches(false, true).is_empty());
    }

    #[test]
    fn after_enumeration_adds_the_patch_switch() {
        let has = |s: &[Switch]| s.iter().any(|s| s.name == AFTER_ENUMERATION);
        assert!(!has(&switches(true, false)));
        assert!(has(&switches(true, true)));
    }

    #[test]
    fn on_merges_into_the_enabled_features() {
        let merged = crate::switches::for_browser(Vec::new(), switches(true, false));
        let enabled = merged
            .iter()
            .find(|s| s.name == "enable-features")
            .and_then(|s| s.value.as_deref())
            .unwrap_or_default();
        assert!(enabled.split(',').any(|f| f == FEATURE));
    }
}
