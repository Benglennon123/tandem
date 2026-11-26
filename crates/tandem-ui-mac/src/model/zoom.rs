//! Page zoom: the steps ⌘= and ⌘- move through, and the level remembered for
//! each host.
//!
//! Levels are whole percents. 100 is the default and is never stored. The app
//! saves [`ZoomPrefs`] to the profile with [`ZoomPrefs::to_text`] and reads it
//! back with [`ZoomPrefs::parse`].

use std::collections::BTreeMap;

use url::Url;

/// The default zoom, in percent.
pub const DEFAULT: u32 = 100;

/// The zoom steps, in percent. The same ladder Chromium and Safari use.
pub const LEVELS: [u32; 15] = [
    25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300,
];

/// The next step up from `percent`. Stays at the largest step.
#[must_use]
pub fn zoom_in(percent: u32) -> u32 {
    LEVELS
        .iter()
        .copied()
        .find(|&l| l > percent)
        .unwrap_or(LEVELS[LEVELS.len() - 1])
}

/// The next step down from `percent`. Stays at the smallest step.
#[must_use]
pub fn zoom_out(percent: u32) -> u32 {
    LEVELS
        .iter()
        .rev()
        .copied()
        .find(|&l| l < percent)
        .unwrap_or(LEVELS[0])
}

/// The label the zoom indicator shows, such as `125%`.
#[must_use]
pub fn label(percent: u32) -> String {
    format!("{percent}%")
}

/// The key a URL's zoom is remembered under: its host, or its scheme for
/// pages without one, such as `file` URLs. `None` for blank pages.
#[must_use]
pub fn key_for(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    match url.host_str() {
        Some(host) => Some(host.to_ascii_lowercase()),
        None if url.scheme() == "about" || url.scheme() == "data" => None,
        None => Some(url.scheme().to_owned()),
    }
}

/// Zoom levels remembered per host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoomPrefs {
    levels: BTreeMap<String, u32>,
}

impl ZoomPrefs {
    /// The level for a URL's host. [`DEFAULT`] when none is remembered.
    #[must_use]
    pub fn level_for(&self, url: &str) -> u32 {
        key_for(url)
            .and_then(|k| self.levels.get(&k).copied())
            .unwrap_or(DEFAULT)
    }

    /// Remembers a level for a URL's host. Returns true if anything changed.
    pub fn set_for(&mut self, url: &str, percent: u32) -> bool {
        let Some(key) = key_for(url) else {
            return false;
        };
        let percent = clamp(percent);
        if percent == DEFAULT {
            self.levels.remove(&key).is_some()
        } else {
            self.levels.insert(key, percent) != Some(percent)
        }
    }

    /// Reads saved prefs: one `host<TAB>percent` per line. Bad lines are skipped.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let levels = text
            .lines()
            .filter_map(|line| {
                let (host, percent) = line.trim().split_once('\t')?;
                let percent = clamp(percent.trim().parse().ok()?);
                (!host.is_empty() && percent != DEFAULT).then(|| (host.to_owned(), percent))
            })
            .collect();
        Self { levels }
    }

    /// Writes the prefs in the form [`ZoomPrefs::parse`] reads.
    #[must_use]
    pub fn to_text(&self) -> String {
        self.levels
            .iter()
            .map(|(host, percent)| format!("{host}\t{percent}\n"))
            .collect()
    }
}

/// Keeps a level inside the ladder's range.
fn clamp(percent: u32) -> u32 {
    percent.clamp(LEVELS[0], LEVELS[LEVELS.len() - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_move_along_the_ladder() {
        assert_eq!(zoom_in(100), 110);
        assert_eq!(zoom_out(100), 90);
        assert_eq!(zoom_in(300), 300);
        assert_eq!(zoom_out(25), 25);
        // Off-ladder levels snap to the next step.
        assert_eq!(zoom_in(105), 110);
        assert_eq!(zoom_out(105), 100);
    }

    #[test]
    fn remembered_per_host() {
        let mut prefs = ZoomPrefs::default();
        assert!(prefs.set_for("https://Example.com/a", 125));
        assert_eq!(prefs.level_for("https://example.com/b?q=1"), 125);
        assert_eq!(prefs.level_for("https://other.com/"), DEFAULT);
        assert!(!prefs.set_for("https://example.com/", 125));
        assert!(prefs.set_for("https://example.com/", DEFAULT));
        assert_eq!(prefs, ZoomPrefs::default());
    }

    #[test]
    fn blank_pages_are_not_remembered() {
        let mut prefs = ZoomPrefs::default();
        assert!(!prefs.set_for("about:blank", 150));
        assert!(!prefs.set_for("not a url", 150));
        assert!(prefs.set_for("file:///tmp/a.html", 150));
        assert_eq!(prefs.level_for("file:///other.html"), 150);
    }

    #[test]
    fn text_round_trips() {
        let mut prefs = ZoomPrefs::default();
        prefs.set_for("https://a.com", 150);
        prefs.set_for("https://b.org", 67);
        assert_eq!(ZoomPrefs::parse(&prefs.to_text()), prefs);
        let messy = ZoomPrefs::parse("a.com\t150\njunk\nb.org\tx\nc.net\t100\nd.io\t9000\n");
        assert_eq!(messy.level_for("https://a.com"), 150);
        assert_eq!(messy.level_for("https://c.net"), DEFAULT);
        assert_eq!(messy.level_for("https://d.io"), 300);
    }

    #[test]
    fn label_is_a_percent() {
        assert_eq!(label(125), "125%");
    }
}
