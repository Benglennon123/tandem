//! The daily usage summary: what the human's tandem holds and how it is set.
//!
//! Sent with the first resource sample of each UTC day, so a feature in use
//! shows up even on a day nobody clicked it. Counts and switches only. See
//! `usage_daily` in docs/telemetry.md. The disk summary goes out with it.

use tandem_settings::{ImportSettings, Settings};
use tandem_telemetry::{Daily, Event};
use tandem_ui_mac::mac::BrowserWindows;
use tandem_ui_mac::model::browser::UsageCounts;

/// Sends the summary if none went out today. Call on the main thread.
pub(super) fn send_if_due(windows: &BrowserWindows) {
    if !tandem_telemetry::daily_due() {
        return;
    }
    let mut counts = UsageCounts::default();
    let (mut window_count, mut tabs, mut panels) = (0, 0, 0);
    windows.each(|chrome| {
        let (c, p) = chrome.usage_counts();
        counts += c;
        panels += p;
        tabs += chrome.page_counts().open;
        window_count += 1;
    });
    let settings = crate::telemetry::last_settings().unwrap_or_default();
    let daily = summary(&settings, counts, [window_count, tabs, panels]);
    tandem_telemetry::record(Event::UsageDaily(Daily {
        tailors: tailor_count(),
        site_rules: site_rule_count(),
        default_browser: tandem_ui_mac::mac::is_default_browser(),
        ..daily
    }));
    super::disk::send();
}

/// The parts of the summary that come from plain data.
fn summary(settings: &Settings, counts: UsageCounts, [windows, tabs, panels]: [usize; 3]) -> Daily {
    let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
    Daily {
        windows: n(windows),
        tabs: n(tabs),
        spaces: n(counts.spaces),
        essentials: n(counts.essentials),
        pinned: n(counts.pinned),
        folders: n(counts.folders),
        web_panels: n(panels),
        blocking: settings.blocking.ads_and_trackers,
        archive_after_hours: settings
            .tabs
            .auto_archive
            .after()
            .map(|d| u32::try_from(d.as_secs() / 3600).unwrap_or(u32::MAX)),
        unload_idle: settings.tabs.unload_idle,
        imported_from: imported_from(&settings.import),
        ..Daily::default()
    }
}

/// Browsers ever imported from.
fn imported_from(import: &ImportSettings) -> Vec<&'static str> {
    [
        ("safari", import.safari.is_some()),
        ("chrome", import.chrome.is_some()),
        ("arc", import.arc.is_some()),
        ("brave", import.brave.is_some()),
        ("zen", import.zen.is_some()),
        ("firefox", import.firefox.is_some()),
    ]
    .into_iter()
    .filter(|(_, done)| *done)
    .map(|(name, _)| name)
    .collect()
}

fn tailor_count() -> u32 {
    crate::tailors::store()
        .and_then(|s| s.list().ok())
        .map_or(0, |l| u32::try_from(l.len()).unwrap_or(u32::MAX))
}

fn site_rule_count() -> u32 {
    let profile = tandem_core::paths::default_profile_dir();
    tandem_site_rules::SiteRuleStore::open(&profile)
        .and_then(|s| s.list())
        .map_or(0, |l| u32::try_from(l.len()).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use tandem_settings::ImportRecord;

    use super::*;

    #[test]
    fn the_summary_reads_settings_and_counts() {
        let mut settings = Settings::default();
        settings.import.arc = Some(ImportRecord::default());
        let counts = UsageCounts {
            spaces: 2,
            essentials: 3,
            pinned: 4,
            folders: 1,
        };
        let d = summary(&settings, counts, [1, 9, 2]);
        assert_eq!((d.windows, d.tabs, d.web_panels), (1, 9, 2));
        assert_eq!((d.spaces, d.essentials, d.pinned, d.folders), (2, 3, 4, 1));
        assert_eq!(d.imported_from, ["arc"]);
        assert_eq!(d.unload_idle, settings.tabs.unload_idle);
        assert_eq!(d.archive_after_hours, None);
    }
}
