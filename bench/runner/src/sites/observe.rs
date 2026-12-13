//! What one browser saw on one site: the probe's answer from inside the page, and what
//! the browser logged while the page was open.

use serde::{Deserialize, Serialize};

/// Which browser, and for tandem whether it blocked ads and trackers.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// tandem as it ships, blocking on.
    On,
    /// tandem with blocking off.
    Off,
    /// Stock Chrome on a fresh profile, the baseline.
    Chrome,
}

impl Mode {
    /// Its name in reports.
    pub fn label(self) -> &'static str {
        match self {
            Self::On => "tandem",
            Self::Off => "blocking off",
            Self::Chrome => "Chrome",
        }
    }
}

/// One expected selector, as the probe found it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Expected {
    /// The selector.
    pub selector: String,
    /// How many elements matched.
    pub found: u32,
    /// Whether any of them showed.
    pub visible: bool,
    /// Whether the browser refused the selector.
    pub invalid: bool,
}

/// One element tandem's hiding stylesheet hid that looks like it matters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenElement {
    /// The rule that hid it.
    pub selector: String,
    /// Its tag, and id if it has one.
    pub tag: String,
    /// Its share of the viewport, in percent, with the stylesheet off.
    pub area_pct: u32,
    /// Its text, in characters, with the stylesheet off.
    pub text_chars: u32,
    /// Whether it is or holds main content, a heading, a form or a video.
    pub landmark: bool,
    /// Whether it is or holds one of the site's expected elements.
    pub expected: bool,
}

/// What tandem's hiding stylesheet hid on the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hidden {
    /// Rules in the stylesheet.
    pub rules: u32,
    /// Elements it matched, not counting those inside another match.
    pub elements: u32,
    /// How many of those show once the stylesheet is off.
    pub shown_without: u32,
    /// Their visible text, in characters, once the stylesheet is off.
    pub text_chars: u32,
    /// Matches that look like they matter.
    pub flagged: Vec<HiddenElement>,
    /// Expected selectors that show only with the stylesheet off.
    pub expect_without: Vec<String>,
}

/// The page's media.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaSeen {
    /// Whether the browser plays H.264 in MP4.
    pub h264: bool,
    /// "available", or the error asking for Widevine gave. Only for DRM sites.
    pub widevine: Option<String>,
    /// `<video>` elements on the page.
    pub videos: u32,
    /// Whether the video's time moved after `play()`.
    pub advanced: bool,
    /// Its time when read, in milliseconds.
    pub time_ms: u64,
    /// Whether it was still paused.
    pub paused: bool,
    /// Its `readyState`.
    pub ready_state: u32,
    /// What `play()` threw.
    pub play_error: Option<String>,
    /// The element's `error`.
    pub error: Option<String>,
}

/// A local feature page's own check, or a step the runner took, and how it went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    /// Whether it worked.
    pub ok: bool,
    /// A short note, or why it failed.
    pub detail: String,
}

/// The probe's answer, `bench/sites/probe.js`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Probe {
    /// The page's address when read.
    pub url: String,
    /// Its title.
    pub title: String,
    /// `document.readyState`.
    pub ready: String,
    /// `document.visibilityState`.
    pub visibility: String,
    /// The browser's user agent.
    pub ua: String,
    /// Characters of visible text.
    pub text_chars: u32,
    /// The site's expected selectors.
    pub expect: Vec<Expected>,
    /// Set when the browser showed its own error page.
    pub problem: Option<String>,
    /// Set when the site showed a bot check or block page.
    pub wall: Option<String>,
    /// Whether a cookie or consent dialog showed.
    pub consent: bool,
    /// Spinners still showing.
    pub loaders: u32,
    /// Text, email and password fields showing.
    pub inputs: u32,
    /// Frames showing.
    pub frames: u32,
    /// Images, drawings and players showing.
    pub visuals: u32,
    /// What tandem's hiding stylesheet hid. None when the page had none.
    pub hidden: Option<Hidden>,
    /// Media, for sites that have it.
    pub media: Option<MediaSeen>,
    /// A feature page's own check, `window.__feature()`.
    pub feature: Option<Check>,
    /// Text saying the browser is unsupported or out of date, with a little around it.
    pub unsupported: Option<String>,
    /// Web APIs the browser lacks, from the probe's list.
    pub apis_missing: Vec<String>,
    /// The client hint brands, as `brand version` pairs.
    pub brands: Option<String>,
}

/// Who a console error is down to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// The site's own code. Runs from before 2026-12-05 called a sandboxed frame's
    /// refusal to run script `refused`, put down to tandem's media watcher. The watcher
    /// no longer runs there, and the rest were the site's own, so those read as this.
    #[serde(alias = "refused")]
    Site,
    /// A request the blocker cancelled.
    Blocking,
    /// Script tandem put in the page, which runs with no source address.
    Injected,
}

/// One console error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleError {
    /// Who it is down to.
    pub origin: Origin,
    /// The script's address. Empty for injected script.
    pub source: String,
    /// The message, cut short.
    pub text: String,
}

/// One browser's visit to one site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    /// The site's name.
    pub site: String,
    /// The browser.
    pub mode: Mode,
    /// Which run this was, from 0, when the suite ran more than once.
    #[serde(default)]
    pub run: u32,
    /// Why opening the page failed, if it did.
    #[serde(default)]
    pub nav_error: Option<String>,
    /// How long opening it took, in milliseconds.
    #[serde(default)]
    pub load_ms: u64,
    /// What the probe read, if it ran.
    #[serde(default)]
    pub probe: Option<Probe>,
    /// Why the probe failed, if it did.
    #[serde(default)]
    pub probe_error: Option<String>,
    /// Lines in the page's accessibility snapshot. tandem only.
    #[serde(default)]
    pub snapshot_lines: Option<u32>,
    /// Console errors while the page was open.
    #[serde(default)]
    pub console: Vec<ConsoleError>,
    /// Requests the blocker cancelled. tandem with blocking on only.
    #[serde(default)]
    pub blocked: Vec<String>,
    /// Whether the page's renderer ended.
    #[serde(default)]
    pub crashed: bool,
    /// Whether the page stopped responding.
    #[serde(default)]
    pub hung: bool,
    /// Permissions the page asked for, such as `camera` or `location`. None is ever
    /// granted. tandem's come from its log, where each unanswered prompt shows, and
    /// Chrome's from a recorder that refuses each ask before any prompt shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<String>,
    /// The site's step, when it has one.
    #[serde(default)]
    pub step: Option<Check>,
    /// The journey's steps, as far as they got.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub journey: Vec<Check>,
}

impl Observation {
    /// A visit with nothing seen yet.
    pub fn new(site: &str, mode: Mode) -> Self {
        Self {
            site: site.to_owned(),
            mode,
            run: 0,
            nav_error: None,
            load_ms: 0,
            probe: None,
            probe_error: None,
            snapshot_lines: None,
            console: Vec::new(),
            blocked: Vec::new(),
            crashed: false,
            hung: false,
            asks: Vec::new(),
            step: None,
            journey: Vec::new(),
        }
    }

    /// Console errors down to `origin`.
    pub fn console_from(&self, origin: Origin) -> usize {
        self.console.iter().filter(|c| c.origin == origin).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_probe_answer_reads_with_fields_missing() {
        let probe: Probe = serde_json::from_value(serde_json::json!({
            "url": "https://a.example/",
            "text_chars": 1200,
            "expect": [{"selector": "h1", "found": 1, "visible": true}],
            "hidden": {"rules": 10, "elements": 2, "flagged": [{"tag": "main", "landmark": true}]},
            "media": {"h264": true, "advanced": true, "widevine": null},
            "some_new_field": 1
        }))
        .unwrap();
        assert_eq!(probe.text_chars, 1200);
        assert!(probe.expect[0].visible);
        assert!(probe.hidden.unwrap().flagged[0].landmark);
        assert!(probe.media.unwrap().advanced);
        assert_eq!(probe.wall, None);
    }
}
