//! The human's settings, kept in one small versioned file in the profile directory.
//!
//! This crate owns the settings model and its file, `<profile>/settings.json`. It holds
//! no UI. The macOS settings page in `tandem-ui-mac` reads and edits it through
//! [`SettingsStore`].
//!
//! # Adding a section
//!
//! Other features add their own section without touching the ones here:
//!
//! 1. Add a struct that derives `Default`, `Serialize` and `Deserialize`, with
//!    `#[serde(default)]` on the struct so missing fields take their defaults.
//! 2. Add it as a field of [`Settings`], also with a default.
//!
//! Older files load without the new section and get its defaults. Unknown fields are
//! ignored, so an older build still reads a newer file. Bump [`VERSION`] only when an
//! existing field changes meaning, and add a step to `store::migrate` for it.

mod agents;
mod appearance;
mod archive;
mod blocking;
mod closed;
mod link_rules;
mod links;
mod panels;
mod replay;
mod search;
mod shortcuts;
mod store;
mod updates;
mod uploads;

use serde::{Deserialize, Serialize};

pub use agents::AgentSettings;
pub use appearance::{
    AgentAccent, AgentActivity, AppearanceSettings, Choice, Density, SidebarSide, Theme, index_of,
};
pub use archive::AutoArchive;
pub use blocking::BlockingSettings;
pub use closed::KeepClosed;
pub use link_rules::{LinkRule, LinkRules, LinkSite, NotASite};
pub use links::{LinkSettings, OtherAppLinks};
pub use panels::{
    DEFAULT_WIDTH as PANEL_DEFAULT_WIDTH, FLAG as PANELS_FLAG, MAX_PANELS,
    MAX_WIDTH as PANEL_MAX_WIDTH, MIN_WIDTH as PANEL_MIN_WIDTH, PanelMode, PanelSettings, WebPanel,
    enabled_by_env as panels_enabled_by_env,
};
pub use replay::ReplaySettings;
pub use search::{SearchEngine, validate_template};
pub use shortcuts::ShortcutSettings;
pub use store::{FILE_NAME, SettingsStore};
pub use updates::UpdateSettings;
pub use uploads::UploadSettings;

/// Current file format version.
pub const VERSION: u32 = 1;

/// Everything the human can change, one field per section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// File format version. Always [`VERSION`] once loaded.
    pub version: u32,
    /// Where the command bar sends searches.
    pub search: SearchSettings,
    /// What was imported from other browsers, and when.
    pub import: ImportSettings,
    /// How tabs behave in the background.
    pub tabs: TabSettings,
    /// How the chrome looks.
    pub appearance: AppearanceSettings,
    /// The first-run welcome.
    pub welcome: WelcomeSettings,
    /// Whether tandem updates itself.
    pub updates: UpdateSettings,
    /// What tandem may report back to help improve it.
    pub telemetry: TelemetrySettings,
    /// Folders agents may upload files from.
    pub uploads: UploadSettings,
    /// Whether agent tabs keep a replay.
    pub replay: ReplaySettings,
    /// Where links from other apps open, and the rules that send some to a space.
    pub links: LinkSettings,
    /// Keyboard shortcuts moved from their defaults.
    pub shortcuts: ShortcutSettings,
    /// Whether tandem keeps what agents did.
    pub agents: AgentSettings,
    /// Whether ads and trackers are blocked.
    pub blocking: BlockingSettings,
    /// Web panels: small pages docked beside the page.
    pub panels: PanelSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            search: SearchSettings::default(),
            import: ImportSettings::default(),
            tabs: TabSettings::default(),
            appearance: AppearanceSettings::default(),
            welcome: WelcomeSettings::default(),
            updates: UpdateSettings::default(),
            telemetry: TelemetrySettings::default(),
            uploads: UploadSettings::default(),
            replay: ReplaySettings::default(),
            links: LinkSettings::default(),
            shortcuts: ShortcutSettings::default(),
            agents: AgentSettings::default(),
            blocking: BlockingSettings::default(),
            panels: PanelSettings::default(),
        }
    }
}

/// The search section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    /// The engine the command bar uses for text that is not a URL.
    pub engine: SearchEngine,
    /// Show the engine's live suggestions in the command bar as you type.
    pub suggestions: bool,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            engine: SearchEngine::default(),
            suggestions: true,
        }
    }
}

/// The tabs section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabSettings {
    /// Human tabs off screen for a while give their page back, and load it again
    /// when selected. Agent tabs, tabs playing sound and the active tab never do.
    pub unload_idle: bool,
    /// Minutes off screen before a tab unloads.
    pub unload_after_minutes: u32,
    /// Human tabs in the Tabs section unused this long are archived: closed into
    /// the closed tabs list. Pinned, Essentials and agent tabs never are.
    pub auto_archive: AutoArchive,
    /// How long closed tabs stay in the Closed list. Quitting always clears it.
    pub keep_closed: KeepClosed,
    /// Leaving a tab whose video plays with sound floats the video in picture in
    /// picture, as Arc and Zen do. A page's own picture in picture button works
    /// either way.
    pub auto_picture_in_picture: bool,
}

impl Default for TabSettings {
    fn default() -> Self {
        Self {
            unload_idle: true,
            unload_after_minutes: 10,
            auto_archive: AutoArchive::Off,
            keep_closed: KeepClosed::UntilQuit,
            auto_picture_in_picture: true,
        }
    }
}

impl TabSettings {
    /// Time off screen before a tab unloads, or `None` when unloading is off.
    #[must_use]
    pub fn unload_after(&self) -> Option<std::time::Duration> {
        (self.unload_idle && self.unload_after_minutes > 0)
            .then(|| std::time::Duration::from_secs(u64::from(self.unload_after_minutes) * 60))
    }
}

/// The first-run welcome. It shows once, on the first launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WelcomeSettings {
    /// Set once the welcome was shown, whether or not it was finished.
    pub shown: bool,
    /// Where the welcome was while it was open. Allowing screen recording makes
    /// macOS quit tandem, so the next launch reopens the welcome here. Cleared
    /// when the welcome is finished or skipped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume: Option<WelcomeResume>,
}

/// A welcome left open when tandem quit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WelcomeResume {
    /// The step that was showing, by its key.
    pub step: String,
    /// The Essentials picked so far, as URL and title. They are added at the end.
    pub essentials: Vec<(String, String)>,
}

/// The telemetry section. Both are on by default and either can be turned off.
/// See `docs/telemetry.md` for exactly what each one sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TelemetrySettings {
    /// Anonymous usage: which features are used, never what is on a page.
    pub usage: bool,
    /// Crash reports and where errors were logged.
    pub crash_reports: bool,
}

impl Default for TelemetrySettings {
    fn default() -> Self {
        Self {
            usage: true,
            crash_reports: true,
        }
    }
}

/// The import section. Each browser is imported once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    /// Imported bookmark folders become Pinned folders, and favorites Essentials.
    pub add_to_sidebar: bool,
    /// An import brings saved passwords too, in a build that keeps them.
    pub with_passwords: bool,
    /// Set once Safari was imported.
    pub safari: Option<ImportRecord>,
    /// Set once Chrome was imported.
    pub chrome: Option<ImportRecord>,
    /// Set once Arc was imported.
    pub arc: Option<ImportRecord>,
    /// Set once Brave was imported.
    pub brave: Option<ImportRecord>,
    /// Set once Zen was imported.
    pub zen: Option<ImportRecord>,
    /// Set once Firefox was imported.
    pub firefox: Option<ImportRecord>,
}

impl Default for ImportSettings {
    fn default() -> Self {
        Self {
            add_to_sidebar: true,
            with_passwords: true,
            safari: None,
            chrome: None,
            arc: None,
            brave: None,
            zen: None,
            firefox: None,
        }
    }
}

/// One finished import.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportRecord {
    /// When it finished, in seconds since the Unix epoch.
    pub at_unix: u64,
    /// Bookmarks brought in.
    pub bookmarks: usize,
    /// History entries brought in.
    pub history: usize,
    /// Saved passwords brought in. `None` until they were.
    pub passwords: Option<usize>,
}

/// Everything that can go wrong in `tandem-settings`.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// Reading or writing the settings file failed.
    #[error("settings file {path}: {source}")]
    Io {
        /// The file.
        path: std::path::PathBuf,
        /// The cause.
        source: std::io::Error,
    },
    /// The settings could not be encoded.
    #[error("encoding settings: {0}")]
    Encode(#[from] serde_json::Error),
    /// The file was written by a newer tandem. It is left alone.
    #[error("settings file is version {0}, newer than this build understands")]
    NewerVersion(u32),
    /// A custom search URL has no `%s`.
    #[error("the search URL needs %s where the search goes")]
    MissingPlaceholder,
    /// A custom search URL is not an http or https URL.
    #[error("the search URL must start with https:// or http://")]
    BadSearchUrl,
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn tabs_unload_after_ten_minutes_by_default() {
        let tabs = TabSettings::default();
        assert_eq!(tabs.unload_after(), Some(Duration::from_secs(10 * 60)));
    }

    #[test]
    fn the_off_switch_and_zero_keep_tabs_loaded() {
        let off = TabSettings {
            unload_idle: false,
            ..TabSettings::default()
        };
        assert_eq!(off.unload_after(), None);
        let zero = TabSettings {
            unload_after_minutes: 0,
            ..TabSettings::default()
        };
        assert_eq!(zero.unload_after(), None);
    }

    #[test]
    fn an_older_file_gets_the_tabs_defaults() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert_eq!(s.tabs, TabSettings::default());
        let s: Settings = serde_json::from_str(r#"{"tabs":{"unload_after_minutes":5}}"#)?;
        assert_eq!(s.tabs.unload_after(), Some(Duration::from_secs(5 * 60)));
        assert_eq!(s.tabs.auto_archive, AutoArchive::Off);
        assert!(s.tabs.auto_picture_in_picture);
        Ok(())
    }

    #[test]
    fn auto_picture_in_picture_can_be_turned_off() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"tabs":{"auto_picture_in_picture":false}}"#)?;
        assert!(!s.tabs.auto_picture_in_picture);
        assert!(s.tabs.unload_idle);
        Ok(())
    }

    #[test]
    fn an_older_file_gets_the_appearance_defaults() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert_eq!(s.appearance, AppearanceSettings::default());
        let s: Settings = serde_json::from_str(r#"{"appearance":{"theme":"ink"}}"#)?;
        assert_eq!(s.appearance.theme, Theme::Dark);
        assert_eq!(s.appearance.accent, AgentAccent::InkBlue);
        Ok(())
    }

    #[test]
    fn an_older_file_shares_until_told_not_to() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert_eq!(s.telemetry, TelemetrySettings::default());
        let s: Settings = serde_json::from_str(r#"{"telemetry":{"usage":false}}"#)?;
        assert!(!s.telemetry.usage);
        assert!(s.telemetry.crash_reports);
        Ok(())
    }

    #[test]
    fn auto_archive_reads_from_the_tabs_section() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"tabs":{"auto_archive":"24h"}}"#)?;
        assert_eq!(s.tabs.auto_archive, AutoArchive::Hours24);
        assert!(s.tabs.unload_idle);
        Ok(())
    }

    #[test]
    fn an_older_import_section_adds_to_the_sidebar() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"import":{"chrome":{"bookmarks":2}}}"#)?;
        assert!(s.import.add_to_sidebar);
        assert_eq!(s.import.chrome.map(|r| r.bookmarks), Some(2));
        assert_eq!(s.import.arc, None);
        Ok(())
    }

    #[test]
    fn an_open_welcome_round_trips_and_a_closed_one_writes_nothing() -> Result<(), serde_json::Error>
    {
        let closed = serde_json::to_string(&WelcomeSettings::default())?;
        assert!(!closed.contains("resume"), "{closed}");
        let open = WelcomeSettings {
            shown: true,
            resume: Some(WelcomeResume {
                step: "permissions".into(),
                essentials: vec![("https://a.test/".into(), "A".into())],
            }),
        };
        let back: WelcomeSettings = serde_json::from_str(&serde_json::to_string(&open)?)?;
        assert_eq!(back, open);
        Ok(())
    }
}
