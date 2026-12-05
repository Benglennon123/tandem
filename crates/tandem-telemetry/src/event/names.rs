//! The closed lists of words events use, and the buckets numbers fall into.
//!
//! Every string an event sends comes from a list here, or from a name the code
//! chose, such as a command's. Nothing a page or the human wrote reaches one.

/// How the human asked for something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// A keyboard shortcut.
    Keyboard,
    /// A menu item picked with the pointer.
    Menu,
    /// A click or a press in the chrome.
    Mouse,
    /// A trackpad swipe.
    Swipe,
    /// A result picked in the command bar.
    CommandBar,
    /// The menu on a tab, folder, space or panel.
    TabMenu,
    /// tandem did it on its own, such as archiving stale tabs.
    Auto,
    /// Something else, such as another app or a script.
    Other,
}

impl Via {
    /// Every value, for tests and the allowlist.
    pub const ALL: [Self; 8] = [
        Self::Keyboard,
        Self::Menu,
        Self::Mouse,
        Self::Swipe,
        Self::CommandBar,
        Self::TabMenu,
        Self::Auto,
        Self::Other,
    ];

    /// The word sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Menu => "menu",
            Self::Mouse => "mouse",
            Self::Swipe => "swipe",
            Self::CommandBar => "command_bar",
            Self::TabMenu => "tab_menu",
            Self::Auto => "auto",
            Self::Other => "other",
        }
    }
}

/// A human feature that is not a chrome command. Commands are `command_used`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// A tab in the sidebar was clicked.
    TabSelected,
    /// An Essentials tile was clicked.
    EssentialOpened,
    /// A pinned tab was clicked.
    PinnedOpened,
    /// A folder was opened or closed.
    FolderToggled,
    /// The sidebar moved to another space.
    SpaceSwitched,
    /// A link opened in Glance.
    GlanceOpened,
    /// A Glance page was kept as a tab.
    GlanceKept,
    /// A web panel was opened.
    WebPanelOpened,
    /// A video went picture in picture.
    PipOpened,
    /// A link from another app opened in a quick window.
    QuickWindowOpened,
    /// Stale tabs were archived.
    AutoArchive,
    /// The human added a site rule for agents.
    SiteRuleAdded,
}

impl Feature {
    /// Every value, for tests and the allowlist.
    pub const ALL: [Self; 12] = [
        Self::TabSelected,
        Self::EssentialOpened,
        Self::PinnedOpened,
        Self::FolderToggled,
        Self::SpaceSwitched,
        Self::GlanceOpened,
        Self::GlanceKept,
        Self::WebPanelOpened,
        Self::PipOpened,
        Self::QuickWindowOpened,
        Self::AutoArchive,
        Self::SiteRuleAdded,
    ];

    /// The word sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TabSelected => "tab_selected",
            Self::EssentialOpened => "essential_opened",
            Self::PinnedOpened => "pinned_opened",
            Self::FolderToggled => "folder_toggled",
            Self::SpaceSwitched => "space_switched",
            Self::GlanceOpened => "glance_opened",
            Self::GlanceKept => "glance_kept",
            Self::WebPanelOpened => "web_panel_opened",
            Self::PipOpened => "pip_opened",
            Self::QuickWindowOpened => "quick_window_opened",
            Self::AutoArchive => "auto_archive",
            Self::SiteRuleAdded => "site_rule_added",
        }
    }
}

/// Something a site wanted that tandem does not do yet, Chrome does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// A page asked for DRM, such as Widevine, and could not get it.
    Drm,
    /// The human tried to install an extension while extensions are off.
    Extension,
    /// A sign-in page wanted a password and the Passwords app had none to fill.
    PasswordFill,
    /// A page in another language, where Chrome would offer to translate.
    Translate,
}

impl Missing {
    /// Every value, for tests and the allowlist.
    pub const ALL: [Self; 4] = [
        Self::Drm,
        Self::Extension,
        Self::PasswordFill,
        Self::Translate,
    ];

    /// The word sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Drm => "drm",
            Self::Extension => "extension",
            Self::PasswordFill => "password_fill",
            Self::Translate => "translate",
        }
    }
}

/// The MCP clients we name. Any other client is `other`, never its own name,
/// since a home-made client's name could say who made it.
pub const CLIENTS: [&str; 13] = [
    "claude-code",
    "claude-desktop",
    "t3-code",
    "codex",
    "cursor",
    "windsurf",
    "vscode",
    "zed",
    "cline",
    "goose",
    "opencode",
    "gemini",
    "other",
];

/// The bucket an MCP client's own name falls in, from [`CLIENTS`].
#[must_use]
pub fn client_kind(name: &str) -> &'static str {
    let n: String = name
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let has = |s: &str| n.contains(s);
    if has("claudecode") {
        "claude-code"
    } else if has("claude") {
        "claude-desktop"
    } else if has("t3") {
        "t3-code"
    } else if has("codex") || has("openai") {
        "codex"
    } else if has("cursor") {
        "cursor"
    } else if has("windsurf") || has("codeium") {
        "windsurf"
    } else if has("vscode") || has("visualstudiocode") || has("copilot") {
        "vscode"
    } else if has("zed") {
        "zed"
    } else if has("cline") || has("roo") {
        "cline"
    } else if has("goose") {
        "goose"
    } else if has("opencode") {
        "opencode"
    } else if has("gemini") {
        "gemini"
    } else {
        "other"
    }
}

/// The kinds of net error a load fails with, from Chromium's number.
pub const NET_KINDS: [&str; 9] = [
    "dns",
    "connection",
    "timeout",
    "certificate",
    "blocked",
    "http",
    "offline",
    "aborted",
    "other",
];

/// The kind of a Chromium net error number, from [`NET_KINDS`]. The ranges are
/// Chromium's own, in `net/base/net_error_list.h`.
#[must_use]
pub fn net_kind(code: i32) -> &'static str {
    match code {
        -106 => "offline",
        -3 => "aborted",
        -105 | -137 => "dns",
        -7 | -118 => "timeout",
        -20 | -22 | -27 | -29 | -301 => "blocked",
        -199..=-100 => "connection",
        -299..=-200 => "certificate",
        -399..=-300 => "http",
        _ => "other",
    }
}

/// Upper bounds, in seconds, of the time buckets. A wait longer than the last
/// one is `over`.
const WAIT_BOUNDS: [(u64, &str); 6] = [
    (10, "under_10s"),
    (60, "under_1m"),
    (300, "under_5m"),
    (1800, "under_30m"),
    (3600, "under_1h"),
    (86_400, "under_1d"),
];

/// Every wait bucket, for tests and the allowlist.
pub const WAIT_BUCKETS: [&str; 7] = [
    "under_10s",
    "under_1m",
    "under_5m",
    "under_30m",
    "under_1h",
    "under_1d",
    "over_1d",
];

/// The bucket a wait of `ms` falls in, from [`WAIT_BUCKETS`].
#[must_use]
pub fn wait_bucket(ms: u64) -> &'static str {
    let secs = ms / 1000;
    WAIT_BOUNDS
        .iter()
        .find(|(bound, _)| secs < *bound)
        .map_or("over_1d", |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_fall_into_known_buckets() {
        assert_eq!(client_kind("claude-code"), "claude-code");
        assert_eq!(client_kind("Claude Code"), "claude-code");
        assert_eq!(client_kind("claude-ai"), "claude-desktop");
        assert_eq!(client_kind("t3-code"), "t3-code");
        assert_eq!(client_kind("codex-mcp-client"), "codex");
        assert_eq!(client_kind("cursor-vscode"), "cursor");
        assert_eq!(client_kind("Visual Studio Code"), "vscode");
        assert_eq!(client_kind("acme-internal-bot for jane@acme.com"), "other");
        assert_eq!(client_kind(""), "other");
        for name in ["claude-code", "x", "Zed", "goose", "opencode"] {
            assert!(CLIENTS.contains(&client_kind(name)));
        }
    }

    #[test]
    fn net_errors_have_a_kind() {
        assert_eq!(net_kind(-105), "dns");
        assert_eq!(net_kind(-102), "connection");
        assert_eq!(net_kind(-118), "timeout");
        assert_eq!(net_kind(-202), "certificate");
        assert_eq!(net_kind(-20), "blocked");
        assert_eq!(net_kind(-310), "http");
        assert_eq!(net_kind(-106), "offline");
        assert_eq!(net_kind(-3), "aborted");
        assert_eq!(net_kind(-1), "other");
        for code in -1000..0 {
            assert!(NET_KINDS.contains(&net_kind(code)));
        }
    }

    #[test]
    fn waits_are_bucketed() {
        assert_eq!(wait_bucket(0), "under_10s");
        assert_eq!(wait_bucket(59_999), "under_1m");
        assert_eq!(wait_bucket(60_000), "under_5m");
        assert_eq!(wait_bucket(100_000_000), "over_1d");
        for ms in [0, 10_000, 299_000, 1_800_000, 3_600_000, 86_400_000] {
            assert!(WAIT_BUCKETS.contains(&wait_bucket(ms)));
        }
    }

    #[test]
    fn words_are_unique_snake_case() {
        let words: Vec<&str> = Via::ALL
            .iter()
            .map(|v| v.as_str())
            .chain(Feature::ALL.iter().map(|f| f.as_str()))
            .chain(Missing::ALL.iter().map(|m| m.as_str()))
            .collect();
        for w in &words {
            assert!(w.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{w}");
        }
        let mut features: Vec<&str> = Feature::ALL.iter().map(|f| f.as_str()).collect();
        features.sort_unstable();
        features.dedup();
        assert_eq!(features.len(), Feature::ALL.len());
    }
}
