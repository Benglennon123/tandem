//! Lets a site's tabs share a renderer process, a few at a time.
//!
//! Chromium's `ProcessPerSiteUpToMainFrameThreshold` lets a new tab join a
//! process of its site while that process holds fewer than [`CAP`] pages, back
//! and forward cached and prerendered ones included, and while it stays under
//! 2 GB. So a crash, an out of memory kill or the hung page sheet's End reaches
//! at most [`CAP`] tabs, never the whole site. Chromium limits it to the default
//! search engine, and turns it off for good once DevTools attaches anywhere.
//! tandem's CEF patch 0011 adds `TandemProcessReuse`, which keeps out only the
//! tabs tandem's own DevTools drives, an agent's tab and its popups. Those never
//! share a process with the human's tabs. See
//! `scripts/release/cef-patches/0011-share-renderers-between-a-sites-tabs.patch`.
//!
//! A tab tandem opens with an address starts in an empty process, and Chromium
//! keeps a tab's first page there unless `PreferWarmRendererProcess` is on. With
//! it, the first page joins a process of its site that has room, as a link or a
//! typed address in an open tab does.
//!
//! Two things keep sharing from slowing the page in front. A page prerendered
//! for a click never joins another tab's process, so it lays out on a main
//! thread of its own. And while a page is shown, the hidden pages in its process
//! are frozen, so a busy one adds no input lag to it. See [`quiet`].
//!
//! Behind `TANDEM_SHARE_RENDERERS`. Without patch 0011 the
//! switches change nothing, since tandem's frame capture and every agent keep the
//! mode off.

pub(crate) mod quiet;

use crate::switches::Switch;

/// The most pages one renderer process holds for a site.
pub(crate) const CAP: u32 = 3;

/// The switches that turn sharing on, or none.
pub(crate) fn switches(on: bool) -> Vec<Switch> {
    if !on {
        return Vec::new();
    }
    vec![
        Switch {
            name: "enable-features".to_owned(),
            value: Some(format!(
                "TandemProcessReuse,\
                 ProcessPerSiteUpToMainFrameThreshold:ProcessPerSiteMainFrameThreshold/{CAP},\
                 MainFrameProcessReuseAllowIPAndLocalhost,\
                 PreferWarmRendererProcess"
            )),
        },
        // Any site, not only the default search engine's.
        Switch {
            name: "disable-features".to_owned(),
            value: Some("ProcessPerSiteForDSE".to_owned()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_adds_nothing() {
        assert!(switches(false).is_empty());
    }

    #[test]
    fn on_merges_with_tandems_features_and_a_cap_given_by_hand_wins() {
        let mut extra = switches(true);
        extra.extend(crate::switches::parse(
            "--enable-features=ProcessPerSiteUpToMainFrameThreshold:ProcessPerSiteMainFrameThreshold/2",
        ));
        let merged = crate::switches::for_browser(Vec::new(), extra);
        let enabled = merged
            .iter()
            .find(|s| s.name == "enable-features")
            .and_then(|s| s.value.clone())
            .unwrap_or_default();
        assert!(enabled.contains("TandemProcessReuse"));
        assert!(enabled.contains("PreferWarmRendererProcess"));
        assert!(enabled.contains("ProcessPerSiteMainFrameThreshold/2"));
        assert!(!enabled.contains("ProcessPerSiteMainFrameThreshold/3"));
        let disabled = merged[0].value.clone().unwrap_or_default();
        assert!(disabled.contains("ProcessPerSiteForDSE"));
    }
}
