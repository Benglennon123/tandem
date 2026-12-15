//! Starts each shared worker in a renderer of its own, so a closed tab's renderer ends.
//!
//! Chromium starts a shared worker in the renderer of the page that created it. When
//! that tab closes or unloads, the worker keeps the renderer alive for as long as other
//! tabs use it, and the closed page's memory stays in it. Signed in to GitHub, whose
//! live updates run in a shared worker, such a renderer held 100 MB, about 60 MB of it
//! the closed page. With `TANDEM_SHARED_WORKER_PROCESS` on, the default, the worker
//! starts in its own renderer, about 14 MB plus the worker, and the creator's renderer
//! ends with its tab. Needs tandem's CEF patch 0019. Chromium without it ignores the
//! switch. See "The extra renderer" in `docs/research/memory-floor.md`.

use crate::switches::Switch;

/// The switch patch 0019 reads in the browser process.
const SWITCH: &str = "tandem-shared-worker-process";

/// The switches that start shared workers in their own renderer when `on`.
#[must_use]
pub(crate) fn switches(on: bool) -> Vec<Switch> {
    if !on {
        return Vec::new();
    }
    vec![Switch {
        name: SWITCH.to_owned(),
        value: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::flags::{SHARED_WORKER_PROCESS, Unset};

    #[test]
    fn the_flag_is_on_unless_set() {
        assert_eq!(SHARED_WORKER_PROCESS.unset, Unset::On);
    }

    #[test]
    fn off_adds_nothing() {
        assert!(switches(false).is_empty());
    }

    #[test]
    fn on_passes_the_switch_through_untouched() {
        let merged = crate::switches::for_browser(Vec::new(), switches(true));
        assert!(merged.iter().any(|s| s.name == SWITCH && s.value.is_none()));
    }
}
