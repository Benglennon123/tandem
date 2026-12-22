//! Every `TANDEM_*` variable, in one list: what it does, what it means unset,
//! and where it is read.
//!
//! This list is the source of truth. Its tests fail when the code or a script
//! reads a `TANDEM_*` variable the list does not name, when the list names one
//! nothing reads, and when the tables in `docs/flags.md` no longer match it.
//! `just flags-doc` writes those tables again.
//!
//! On-off variables read through [`Flag::is_on`], so they all take the same
//! values: `1` turns one on and `0` turns it off. Any other value leaves it as
//! it is unset, and [`misread`] names it so the app can log a warning.

/// What a variable is for, which decides where `docs/flags.md` lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A feature waiting to ship, or the one switch for a safety feature.
    Product,
    /// Changes behaviour for a test or measuring run. Not for a human.
    Test,
    /// Measures or drives a run with nobody at the Mac.
    Hook,
    /// Moves where the app keeps its files or listens.
    Path,
    /// Read when the app is built. A shipped app cannot change it.
    Build,
    /// Read only by the scripts that make and publish a release.
    Release,
    /// Read by dev scripts and tests, never by the app.
    Dev,
}

impl Kind {
    /// Every kind, in the order `docs/flags.md` lists them.
    pub const ALL: [Kind; 7] = [
        Kind::Product,
        Kind::Test,
        Kind::Hook,
        Kind::Path,
        Kind::Build,
        Kind::Release,
        Kind::Dev,
    ];

    /// The heading of this kind's table in `docs/flags.md`.
    #[must_use]
    pub fn heading(self) -> &'static str {
        match self {
            Kind::Product => "Product flags",
            Kind::Test => "Test switches",
            Kind::Hook => "Dev hooks",
            Kind::Path => "Path overrides",
            Kind::Build => "Build inputs",
            Kind::Release => "Release inputs",
            Kind::Dev => "Dev tooling",
        }
    }
}

/// What a variable means when it is not set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unset {
    /// An on-off switch that is on.
    On,
    /// An on-off switch that is off.
    Off,
    /// A value, described in words.
    Means(&'static str),
}

/// One `TANDEM_*` variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    /// The variable's name.
    pub name: &'static str,
    /// What it is for.
    pub kind: Kind,
    /// What it does, in one sentence.
    pub what: &'static str,
    /// What it means unset.
    pub unset: Unset,
    /// The file that reads it, from the repo root.
    pub read_in: &'static str,
}

impl Flag {
    /// The variable's value, if it is set to valid UTF-8.
    #[must_use]
    pub fn value(&self) -> Option<String> {
        std::env::var(self.name).ok()
    }

    /// Whether an on-off variable is on: its value if it is one of the words
    /// [`parse_switch`] knows, otherwise what it means unset.
    #[must_use]
    pub fn is_on(&self) -> bool {
        parse_switch(self.value().as_deref()).unwrap_or(self.unset == Unset::On)
    }
}

/// Reads an on-off value: `1` is on and `0` is off, with white space around.
/// Anything else is `None`.
#[must_use]
pub fn parse_switch(value: Option<&str>) -> Option<bool> {
    match value?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// On-off variables set to something other than `1` or `0`, with their values.
/// Each is read as unset. The app logs them at launch, so a typo such as
/// `TANDEM_RECIPES=true` does not pass in silence.
#[must_use]
pub fn misread() -> Vec<(&'static str, String)> {
    ALL.iter()
        .filter(|f| matches!(f.unset, Unset::On | Unset::Off))
        .filter_map(|f| {
            let value = f.value()?;
            parse_switch(Some(&value))
                .is_none()
                .then_some((f.name, value))
        })
        .collect()
}

/// The variable named `name`, if the list has it.
#[must_use]
pub fn find(name: &str) -> Option<&'static Flag> {
    ALL.iter().find(|f| f.name == name)
}

const fn flag(
    name: &'static str,
    kind: Kind,
    what: &'static str,
    unset: Unset,
    read_in: &'static str,
) -> Flag {
    Flag {
        name,
        kind,
        what,
        unset,
        read_in,
    }
}

/// Recipes: `save_recipe`, `run_recipe` and the store in the profile.
pub const RECIPES: Flag = flag(
    "TANDEM_RECIPES",
    Kind::Product,
    "Recipes: saving a code mode script that worked and running it again without the model.",
    Unset::Off,
    "crates/tandem-recipes/src/lib.rs",
);
/// The optional tandem account, signed in through WorkOS.
pub const ACCOUNT: Flag = flag(
    "TANDEM_ACCOUNT",
    Kind::Product,
    "The tandem account: sign in through WorkOS, kept in the Keychain.",
    Unset::Off,
    "crates/tandem-account/src/lib.rs",
);
/// Tailors: CSS and JavaScript the human keeps per site.
pub const TAILORS: Flag = flag(
    "TANDEM_TAILORS",
    Kind::Product,
    "Tailors: the store, the review card, the page menu and the agent's tailor tools.",
    Unset::Off,
    "crates/tandem-tailors/src/lib.rs",
);
/// Web panels beside the page.
pub const WEB_PANELS: Flag = flag(
    "TANDEM_WEB_PANELS",
    Kind::Product,
    "Web panels: the icons, menu items, commands and panel pages.",
    Unset::Off,
    "crates/tandem-settings/src/panels.rs",
);
/// Turns loading the command bar's top match ahead off, or down, for measuring.
pub const LOAD_AHEAD: Flag = flag(
    "TANDEM_LOAD_AHEAD",
    Kind::Test,
    "`0` stops the command bar loading its top match ahead. `lookup` and `warm` stop early, for measuring.",
    Unset::On,
    "crates/tandem-ui-mac/src/model/ahead.rs",
);
/// Shows a page opened again as it looked on an earlier visit while it loads.
pub const PICTURE_BOOK: Flag = flag(
    "TANDEM_PICTURE_BOOK",
    Kind::Product,
    "Every page shown keeps a picture of its screen on disk, and a page opened again shows it until the live page paints.",
    Unset::Off,
    "apps/tandem-shell/src/picture_book/mod.rs",
);
/// Fills, saves and imports passwords with Chromium's password manager.
pub const PASSWORDS: Flag = flag(
    "TANDEM_PASSWORDS",
    Kind::Product,
    "Saved passwords fill in the human's tabs, a sign-in offers to save, Settings > Passwords lists them, and Settings > Import brings passwords from other browsers. On without it in a build signed with a keychain access group, where the store's key is real. Turns them on in any other build too, where the key is a constant, so use only made-up logins there. Needs CEF patches 0012 and 0014.",
    Unset::Off,
    "crates/tandem-engine-cef/src/passwords/mod.rs",
);
/// FedCM sign-in, such as "Sign in with Google", with CEF patch 0016.
pub const FEDCM: Flag = flag(
    "TANDEM_FEDCM",
    Kind::Product,
    "Sites can use FedCM, the sign-in Chrome uses for \"Sign in with Google\". The account chooser shows over the tab, only in the human's tabs. Needs CEF patch 0016: a CEF without it keeps FedCM off, since it crashes there.",
    Unset::On,
    "crates/tandem-engine-cef/src/fedcm/mod.rs",
);
/// Unloads quiet background tabs after 2 minutes, keeping the one left last.
pub const ONE_LIVE_PAGE: Flag = flag(
    "TANDEM_ONE_LIVE_PAGE",
    Kind::Product,
    "Quiet background tabs unload after 120 s off screen, except the tab left last, pinned tabs, Essentials, calls and pages with unsent input.",
    Unset::On,
    "apps/tandem-shell/src/settings.rs",
);
/// Unloaded tabs keep their browser and history, with CEF patch 0009.
pub const DISCARD_KEEPS_HISTORY: Flag = flag(
    "TANDEM_DISCARD_KEEPS_HISTORY",
    Kind::Product,
    "An unloaded tab keeps its back and forward history: Chromium discards its page and keeps the browser, as Chrome's tab discarding does. Needs CEF patch 0009.",
    Unset::On,
    "crates/tandem-engine-cef/src/embed/discard.rs",
);
/// Lays out and paints a prerendered page before the click.
pub const PRERENDER_EARLY_PAINT: Flag = flag(
    "TANDEM_PRERENDER_EARLY_PAINT",
    Kind::Product,
    "A prerendered link lays out and paints at DOMContentLoaded, before the click, so its first frame after the click is cheaper. Needs CEF patch 0010. `0` turns it off.",
    Unset::On,
    "crates/tandem-engine-cef/src/link_ahead/prerender.rs",
);
/// Shows a history entry's picture at once on back and forward, while it loads.
pub const GHOST_HISTORY: Flag = flag(
    "TANDEM_GHOST_HISTORY",
    Kind::Product,
    "Back and forward to a page the back/forward cache let go show its picture at once, from the picture book or as it was left scrolled, until it paints. Needs `TANDEM_PICTURE_BOOK` for pages left at their top.",
    Unset::On,
    "apps/tandem-shell/src/ghost_history.rs",
);
/// A loaded tab coming back shows its last frame until its page draws again.
pub const LIVE_TAB_FRAME: Flag = flag(
    "TANDEM_LIVE_TAB_FRAME",
    Kind::Product,
    "A loaded tab brought to the front shows the picture taken as it hid until its page draws a new frame, for when Chromium dropped the tab's frame on the GPU (CEF patch 0017's `--tandem-saved-frames`).",
    Unset::Off,
    "apps/tandem-shell/src/chrome/content.rs",
);
/// Streaming sites open in WebKit, which plays protected media.
pub const STREAMING_IN_WEBKIT: Flag = flag(
    "TANDEM_STREAMING_IN_WEBKIT",
    Kind::Product,
    "Spotify's web player opens in WebKit, which plays protected media through FairPlay. Needs macOS 14. Set it to 0 to keep it in Chromium, where it does not play. Agents can't drive those tabs, and nothing is blocked in them.",
    Unset::On,
    "apps/tandem-shell/src/chrome/webkit_tabs.rs",
);
/// A site's tabs share a renderer, a few at a time, with CEF patch 0011.
pub const SHARE_RENDERERS: Flag = flag(
    "TANDEM_SHARE_RENDERERS",
    Kind::Product,
    "Up to 3 tabs of one site share a renderer process while it stays under 2 GB, so a crash or End reaches at most 3 tabs. Agents' tabs never share. Needs CEF patch 0011.",
    Unset::Off,
    "crates/tandem-engine-cef/src/share_renderers/mod.rs",
);
/// Lets the video capture process exit once no page listens for camera changes.
pub const RELEASE_VIDEO_CAPTURE: Flag = flag(
    "TANDEM_RELEASE_VIDEO_CAPTURE",
    Kind::Product,
    "Lets the video capture process, about 12 MB, exit 15 s after the last page stops listening for `devicechange` and nothing captures. It starts again on the next enumeration. Set it to 0 to keep the process until quit.",
    Unset::On,
    "crates/tandem-engine-cef/src/video_capture_release.rs",
);
/// Lets the video capture process exit after a page that only enumerated devices.
pub const RELEASE_VIDEO_AFTER_ENUMERATION: Flag = flag(
    "TANDEM_RELEASE_VIDEO_AFTER_ENUMERATION",
    Kind::Product,
    "With `TANDEM_RELEASE_VIDEO_CAPTURE` on, an `enumerateDevices()` also starts its timer, so the video capture process, about 12 MB, exits about 15 s after a page that only listed devices, as Google pages do. Needs CEF patch 0018. Set it to 0 to start the timer only when a `devicechange` listener goes.",
    Unset::On,
    "crates/tandem-engine-cef/src/video_capture_release.rs",
);
/// Starts each shared worker in a renderer of its own.
pub const SHARED_WORKER_PROCESS: Flag = flag(
    "TANDEM_SHARED_WORKER_PROCESS",
    Kind::Product,
    "Starts each shared worker in a renderer of its own, so closing the tab that created it ends that tab's renderer, rather than the worker keeping it and the closed page's memory alive. Needs tandem's CEF patch 0019. Set it to 0 to start workers in their creator's renderer, as Chromium does.",
    Unset::On,
    "crates/tandem-engine-cef/src/shared_worker_process.rs",
);
/// Forces the passkey bridge on without the entitlement.
pub const PASSKEYS: Flag = flag(
    "TANDEM_PASSKEYS",
    Kind::Product,
    "Forces the passkey bridge on without the entitlement. Requests then fail with `NotAllowedError`. A build signed with the entitlement has it on anyway.",
    Unset::Off,
    "apps/tandem-shell/src/passkeys.rs",
);
/// Agent approvals for what cannot be undone.
pub const APPROVALS: Flag = flag(
    "TANDEM_APPROVALS",
    Kind::Product,
    "Agents ask before what cannot be undone. Test runs on fixture sites turn it off with `0`.",
    Unset::On,
    "apps/tandem-shell/src/agents.rs",
);

/// Extra Chromium switches for the browser process.
pub const CHROMIUM_SWITCHES: Flag = flag(
    "TANDEM_CHROMIUM_SWITCHES",
    Kind::Test,
    "Adds Chromium switches, such as `--show-fps-counter`, and merges feature lists with tandem's own. A build signed with a keychain access group ignores it.",
    Unset::Means("None"),
    "crates/tandem-engine-cef/src/switches.rs",
);
/// Pretended memory pressure.
pub const MEMORY_PRESSURE: Flag = flag(
    "TANDEM_MEMORY_PRESSURE",
    Kind::Test,
    "Pretends macOS reports `warn` or `critical` memory pressure.",
    Unset::Means("The kernel's level"),
    "crates/tandem-memory/src/pressure.rs",
);
/// Lets Chromium download and run the Widevine CDM.
pub const WIDEVINE: Flag = flag(
    "TANDEM_WIDEVINE",
    Kind::Test,
    "Lets Chromium download and run Google's Widevine CDM, for `just media-test --suite drm`. Off, tandem keeps it out.",
    Unset::Off,
    "crates/tandem-engine-cef/src/widevine.rs",
);
/// Extra folders an agent may upload from.
pub const UPLOAD_DIRS: Flag = flag(
    "TANDEM_UPLOAD_DIRS",
    Kind::Test,
    "Adds folders an agent's `uploadFile` may read from.",
    Unset::Means("Downloads and settings only"),
    "crates/tandem-core/src/paths.rs",
);
/// Telemetry opt-out from the environment.
pub const TELEMETRY: Flag = flag(
    "TANDEM_TELEMETRY",
    Kind::Test,
    "`off` sends no usage or crash reports, as `DO_NOT_TRACK` does. A human may use it too.",
    Unset::Means("Settings decide"),
    "crates/tandem-telemetry/src/consent.rs",
);
/// Waits between the tabs a launch opens.
pub const LAUNCH_TAB_GAP_MS: Flag = flag(
    "TANDEM_LAUNCH_TAB_GAP_MS",
    Kind::Test,
    "Waits between the tabs a launch opens, such as `5000,5000,65000`.",
    Unset::Means("All at once"),
    "apps/tandem-shell/src/chrome/launch_tabs.rs",
);

/// Launch without taking focus.
pub const LAUNCH_BACKGROUND: Flag = flag(
    "TANDEM_LAUNCH_BACKGROUND",
    Kind::Hook,
    "Launches without taking focus.",
    Unset::Off,
    "apps/tandem-shell/src/unattended.rs",
);
/// Deletes copies of the test key before a launch, in a build made with `TANDEM_KEY_TEST`.
pub const KEY_TEST_DROP: Flag = flag(
    "TANDEM_KEY_TEST_DROP",
    Kind::Hook,
    "`this-mac` or `all`: deletes those copies of the test key at launch, for `password-key-check.py --icloud`. Only in a build made with `TANDEM_KEY_TEST`. It never touches another item.",
    Unset::Means("Deletes nothing"),
    "crates/tandem-engine-cef/src/keychain/test_key.rs",
);
/// The visual probe's folder.
pub const PROBE_DIR: Flag = flag(
    "TANDEM_PROBE_DIR",
    Kind::Hook,
    "Writes each window as a PNG, and `probe.json`, to this folder after launch.",
    Unset::Means("No probe"),
    "crates/tandem-ui-mac/src/mac/probe.rs",
);
/// The typing probe's script.
pub const TYPE_SCRIPT: Flag = flag(
    "TANDEM_TYPE_SCRIPT",
    Kind::Hook,
    "Types each line of this file into the command bar and presses Return.",
    Unset::Means("No probe"),
    "crates/tandem-ui-mac/src/mac/controller/type_probe.rs",
);
/// The instant benchmark's driver socket.
pub const INSTANT_DRIVER: Flag = flag(
    "TANDEM_INSTANT_DRIVER",
    Kind::Hook,
    "Listens on this socket for the instant benchmark's and the README demo's acts: the command bar, switching tabs and the pointer on the chrome.",
    Unset::Means("No driver"),
    "crates/tandem-ui-mac/src/mac/controller/instant_driver/mod.rs",
);
/// The memory benchmark's window size.
pub const BENCH_WINDOW: Flag = flag(
    "TANDEM_BENCH_WINDOW",
    Kind::Hook,
    "Fixes the first window's size, such as `1280x820`, and keeps it out of the saved frame.",
    Unset::Means("The saved frame"),
    "crates/tandem-ui-mac/src/model/windows.rs",
);
/// Seconds the app counts as in front after launch.
pub const BENCH_FRONT_SECS: Flag = flag(
    "TANDEM_BENCH_FRONT_SECS",
    Kind::Hook,
    "Counts the app as in front for this many seconds, so idle relief waits.",
    Unset::Means("0"),
    "apps/tandem-shell/src/chrome/relief/mod.rs",
);
/// Frees caches while tandem is in front and nobody has touched it for a while.
pub const FRONT_RELIEF_SECS: Flag = flag(
    "TANDEM_FRONT_RELIEF_SECS",
    Kind::Product,
    "Frees Chromium's caches while tandem is in front, once there has been no input and no page load or tab switch for this many seconds. 0 turns it off.",
    Unset::Means("10"),
    "apps/tandem-shell/src/chrome/relief/front.rs",
);
/// The energy benchmark puts the window off screen.
pub const BENCH_OFF_SCREEN: Flag = flag(
    "TANDEM_BENCH_OFF_SCREEN",
    Kind::Hook,
    "With a background launch, puts the first window far off screen instead of in front of other apps.",
    Unset::Means("Off"),
    "apps/tandem-shell/src/unattended.rs",
);
/// Seconds after launch the energy benchmark minimizes every window.
pub const BENCH_MINIMIZE_SECS: Flag = flag(
    "TANDEM_BENCH_MINIMIZE_SECS",
    Kind::Hook,
    "Minimizes every window this many seconds after launch, behind other apps first.",
    Unset::Means("Never"),
    "apps/tandem-shell/src/unattended.rs",
);
/// The day benchmark's script.
pub const BENCH_DAY: Flag = flag(
    "TANDEM_BENCH_DAY",
    Kind::Hook,
    "Runs a day of browsing from this script file. `just mem-day` writes it.",
    Unset::Means("No script runs"),
    "apps/tandem-shell/src/chrome/bench_day.rs",
);
/// How many times faster than real time the day benchmark runs.
pub const BENCH_TIME_SCALE: Flag = flag(
    "TANDEM_BENCH_TIME_SCALE",
    Kind::Hook,
    "Speeds the day script, the unload times and the unload check up this many times.",
    Unset::Means("1"),
    "apps/tandem-shell/src/chrome/bench_day.rs",
);
/// Day-time seconds before a hidden tab unloads, over the setting.
pub const BENCH_UNLOAD_AFTER_SECS: Flag = flag(
    "TANDEM_BENCH_UNLOAD_AFTER_SECS",
    Kind::Hook,
    "Seconds off screen before a tab unloads, for one benchmark variant. 0 never unloads.",
    Unset::Means("The setting"),
    "apps/tandem-shell/src/chrome/bench_day.rs",
);
/// Day-time seconds off screen before a tab can unload under pressure.
pub const BENCH_PRESSURE_AFTER_SECS: Flag = flag(
    "TANDEM_BENCH_PRESSURE_AFTER_SECS",
    Kind::Hook,
    "Seconds off screen before a tab can unload under memory pressure.",
    Unset::Means("60"),
    "apps/tandem-shell/src/chrome/bench_day.rs",
);
/// Day-time seconds before a quiet tab unloads with one live page.
pub const BENCH_SOON_AFTER_SECS: Flag = flag(
    "TANDEM_BENCH_SOON_AFTER_SECS",
    Kind::Hook,
    "Seconds off screen before a quiet tab unloads with `TANDEM_ONE_LIVE_PAGE`.",
    Unset::Means("120"),
    "apps/tandem-shell/src/chrome/bench_day.rs",
);
/// Day-time seconds away before the page in front unloads.
pub const BENCH_AWAY_AFTER_SECS: Flag = flag(
    "TANDEM_BENCH_AWAY_AFTER_SECS",
    Kind::Hook,
    "Seconds away from tandem before the tab in front and the tab left last unload. 0 never unloads them.",
    Unset::Means("1800, or never in a day script"),
    "apps/tandem-shell/src/chrome/bench_day.rs",
);
/// The least a tab must hold to unload under pressure.
pub const BENCH_PRESSURE_MIN_MB: Flag = flag(
    "TANDEM_BENCH_PRESSURE_MIN_MB",
    Kind::Hook,
    "Megabytes a tab must hold to unload under memory pressure.",
    Unset::Means("32"),
    "apps/tandem-shell/src/chrome/bench_day.rs",
);
/// Keeps a benchmark run's windows invisible.
pub const BENCH_BEHIND: Flag = flag(
    "TANDEM_BENCH_BEHIND",
    Kind::Hook,
    "`1` makes every window transparent and click-through, and orders the first behind other apps.",
    Unset::Means("Windows show"),
    "crates/tandem-ui-mac/src/model/windows.rs",
);
/// How often memory is logged.
pub const MEMORY_SAMPLE_SECS: Flag = flag(
    "TANDEM_MEMORY_SAMPLE_SECS",
    Kind::Hook,
    "How often the memory sample is logged, in seconds.",
    Unset::Means("60"),
    "apps/tandem-shell/src/main.rs",
);

/// The responsiveness benchmark's scripted session.
pub const RESPONSIVENESS_SESSION: Flag = flag(
    "TANDEM_RESPONSIVENESS_SESSION",
    Kind::Hook,
    "Runs this many rounds of the responsiveness benchmark's scripted session inside the app.",
    Unset::Means("No session"),
    "apps/tandem-shell/src/responsiveness/session.rs",
);
/// The file whose arrival starts the scripted session.
pub const RESPONSIVENESS_START: Flag = flag(
    "TANDEM_RESPONSIVENESS_START",
    Kind::Hook,
    "Starts the scripted session once this file exists.",
    Unset::Means("Starts after the delay"),
    "apps/tandem-shell/src/responsiveness/session.rs",
);
/// How long the scripted session waits without a start file.
pub const RESPONSIVENESS_DELAY_MS: Flag = flag(
    "TANDEM_RESPONSIVENESS_DELAY_MS",
    Kind::Hook,
    "How long the scripted session waits before it starts, without a start file.",
    Unset::Means("3000"),
    "apps/tandem-shell/src/responsiveness/session.rs",
);
/// The page new tabs in the scripted session open.
pub const RESPONSIVENESS_URL: Flag = flag(
    "TANDEM_RESPONSIVENESS_URL",
    Kind::Hook,
    "The page new tabs open during the scripted session.",
    Unset::Means("`about:blank`"),
    "apps/tandem-shell/src/responsiveness/session.rs",
);

/// The profile folder.
pub const PROFILE: Flag = flag(
    "TANDEM_PROFILE",
    Kind::Path,
    "The profile folder: settings, session, history and the rest.",
    Unset::Means("`~/Library/Application Support/tandem`"),
    "crates/tandem-core/src/paths.rs",
);
/// Chromium's cache, cookies and storage.
pub const CEF_CACHE: Flag = flag(
    "TANDEM_CEF_CACHE",
    Kind::Path,
    "Chromium's folder, which holds cookies and site storage.",
    Unset::Means("`~/Library/Application Support/tandem/cef`"),
    "apps/tandem-shell/src/main.rs",
);
/// The MCP socket.
pub const SOCKET: Flag = flag(
    "TANDEM_SOCKET",
    Kind::Path,
    "The socket the app serves MCP on and `tandem-mcp` connects to.",
    Unset::Means("`~/Library/Application Support/tandem/tandem.sock`"),
    "crates/tandem-core/src/paths.rs",
);
/// The app `tandem-mcp` starts.
pub const APP: Flag = flag(
    "TANDEM_APP",
    Kind::Path,
    "The app `tandem-mcp` starts when none is running.",
    Unset::Means("The app it sits in, else by bundle id"),
    "apps/tandem-mcp-stdio/src/launch.rs",
);

/// Every variable, in the order `docs/flags.md` lists them within each kind.
pub const ALL: &[Flag] = &[
    RECIPES,
    ACCOUNT,
    TAILORS,
    WEB_PANELS,
    LOAD_AHEAD,
    PICTURE_BOOK,
    PASSWORDS,
    FEDCM,
    ONE_LIVE_PAGE,
    DISCARD_KEEPS_HISTORY,
    PRERENDER_EARLY_PAINT,
    GHOST_HISTORY,
    LIVE_TAB_FRAME,
    STREAMING_IN_WEBKIT,
    SHARE_RENDERERS,
    RELEASE_VIDEO_CAPTURE,
    RELEASE_VIDEO_AFTER_ENUMERATION,
    SHARED_WORKER_PROCESS,
    PASSKEYS,
    APPROVALS,
    CHROMIUM_SWITCHES,
    MEMORY_PRESSURE,
    WIDEVINE,
    UPLOAD_DIRS,
    TELEMETRY,
    LAUNCH_TAB_GAP_MS,
    LAUNCH_BACKGROUND,
    KEY_TEST_DROP,
    PROBE_DIR,
    TYPE_SCRIPT,
    INSTANT_DRIVER,
    BENCH_WINDOW,
    BENCH_FRONT_SECS,
    FRONT_RELIEF_SECS,
    BENCH_OFF_SCREEN,
    BENCH_MINIMIZE_SECS,
    BENCH_DAY,
    BENCH_TIME_SCALE,
    BENCH_UNLOAD_AFTER_SECS,
    BENCH_PRESSURE_AFTER_SECS,
    BENCH_SOON_AFTER_SECS,
    BENCH_AWAY_AFTER_SECS,
    BENCH_PRESSURE_MIN_MB,
    BENCH_BEHIND,
    MEMORY_SAMPLE_SECS,
    RESPONSIVENESS_SESSION,
    RESPONSIVENESS_START,
    RESPONSIVENESS_DELAY_MS,
    RESPONSIVENESS_URL,
    PROFILE,
    CEF_CACHE,
    SOCKET,
    APP,
    flag(
        "TANDEM_WORKOS_CLIENT_ID",
        Kind::Build,
        "The WorkOS client ID the tandem account signs in with. Public, not a secret.",
        Unset::Means("The staging client"),
        "crates/tandem-account/src/config.rs",
    ),
    flag(
        "TANDEM_KEY_TEST",
        Kind::Build,
        "Names the Keychain item `tandem key test` instead of `tandem Safe Storage`, so a signed check never touches the human's key. Only a `--try` build takes it.",
        Unset::Means("The real item"),
        "crates/tandem-engine-cef/src/keychain/mod.rs",
    ),
    flag(
        "TANDEM_FEEDBACK_SURVEY",
        Kind::Build,
        "The ID of the PostHog survey that Send feedback answers. With `TANDEM_TELEMETRY_KEY` it lets a release build send feedback.",
        Unset::Means("Feedback can't be sent from this build"),
        "crates/tandem-telemetry/src/feedback.rs",
    ),
    flag(
        "TANDEM_TELEMETRY_KEY",
        Kind::Build,
        "The PostHog project key. Without it a release build sends nothing. Debug builds never send.",
        Unset::Means("Sends nothing"),
        "crates/tandem-telemetry/src/consent.rs",
    ),
    flag(
        "TANDEM_TELEMETRY_CHANNEL",
        Kind::Build,
        "`release` marks every event from a build made for people to use. `just release` sets it.",
        Unset::Means("Events say `dev`"),
        "crates/tandem-telemetry/src/consent.rs",
    ),
    flag(
        "TANDEM_TELEMETRY_HOST",
        Kind::Build,
        "The PostHog host.",
        Unset::Means("The EU host"),
        "crates/tandem-telemetry/src/consent.rs",
    ),
    flag(
        "TANDEM_VERSION",
        Kind::Build,
        "`CFBundleShortVersionString` and the disk image's name.",
        Unset::Means("`0.0.0`"),
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_BUILD",
        Kind::Build,
        "`CFBundleVersion`.",
        Unset::Means("The commit count"),
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_UPDATES",
        Kind::Build,
        "`1` embeds Sparkle and writes the feed and key into `Info.plist`. Without it the app never updates.",
        Unset::Off,
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_SITE_URL",
        Kind::Build,
        "The site in the feed URL. Fixed for every copy once a release ships.",
        Unset::Means("Required with updates"),
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_UPDATE_PUBLIC_KEY_FILE",
        Kind::Build,
        "A throwaway public update key, for trying updates.",
        Unset::Means("`apps/tandem-shell/sparkle-public-key`"),
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_BUNDLE_ID",
        Kind::Build,
        "The dev build's bundle id, from `dev-env.sh`. The disk image unsets it.",
        Unset::Means("`com.tandem-browser.tandem`"),
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_APP_NAME",
        Kind::Build,
        "The dev build's name, from `dev-env.sh`. The disk image unsets it.",
        Unset::Means("`tandem`"),
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_APP_ICON",
        Kind::Build,
        "The dev build's icon, from `dev-env.sh`. The disk image unsets it.",
        Unset::Means("`AppIcon`"),
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_PASSKEYS_ENTITLED",
        Kind::Build,
        "`1` signs with the passkey entitlement and embeds the provisioning profile. It turns the passkey bridge on, which hides Touch ID passkeys saved before.",
        Unset::Off,
        "scripts/release/bundle-shell-macos.sh",
    ),
    flag(
        "TANDEM_PROVISIONING_PROFILE",
        Kind::Build,
        "The Developer ID provisioning profile. It grants the keychain access groups, for Chromium's key and Touch ID passkeys, and the passkey entitlement.",
        Unset::Means("Mock keychain. Required for a release and for passkeys"),
        "scripts/release/sign-macos.sh",
    ),
    flag(
        "TANDEM_SIGN_IDENTITY",
        Kind::Build,
        "The Developer ID Application identity.",
        Unset::Means("Ad hoc signing"),
        "scripts/release/sign-macos.sh",
    ),
    flag(
        "TANDEM_RELEASE_SIGN",
        Kind::Build,
        "`1` signs for notarization. `release-macos.sh` sets it.",
        Unset::Off,
        "scripts/release/make-dmg-macos.sh",
    ),
    flag(
        "TANDEM_LICENSES_RUST",
        Kind::Build,
        "`1` runs cargo-about for the Rust licenses. Release builds always do.",
        Unset::Means("Off in debug builds"),
        "scripts/release/licenses.sh",
    ),
    flag(
        "TANDEM_NOTARY_PROFILE",
        Kind::Release,
        "The notarytool keychain profile.",
        Unset::Means("Required"),
        "scripts/release/release-macos.sh",
    ),
    flag(
        "TANDEM_RELEASES_DIR",
        Kind::Release,
        "Where every release's archive is kept, for deltas.",
        Unset::Means("`~/Library/Application Support/tandem-releases`"),
        "scripts/release/release-macos.sh",
    ),
    flag(
        "TANDEM_UPDATE_KEY_FILE",
        Kind::Release,
        "A private key file to sign the feed with instead of the keychain's.",
        Unset::Means("The login keychain"),
        "scripts/release/release-macos.sh",
    ),
    flag(
        "TANDEM_SPARKLE_DIR",
        Kind::Release,
        "Where Sparkle's tools are unpacked.",
        Unset::Means("Under `~/Library/Caches/tandem`"),
        "scripts/release/sparkle.sh",
    ),
    flag(
        "TANDEM_DMG_TOOLS",
        Kind::Release,
        "Where the disk image tools are installed.",
        Unset::Means("Under `~/Library/Caches/tandem`"),
        "scripts/release/make-dmg-macos.sh",
    ),
    flag(
        "TANDEM_DEV_DIR",
        Kind::Dev,
        "Where `dev-env.sh` keeps this checkout's profile, socket and cache.",
        Unset::Means("`~/Library/Application Support/tandem/dev/<checkout>`"),
        "scripts/dev/dev-env.sh",
    ),
    flag(
        "TANDEM_DEV_SHARED",
        Kind::Dev,
        "`1` makes a dev build use the shared everyday defaults.",
        Unset::Off,
        "scripts/dev/dev-env.sh",
    ),
    flag(
        "TANDEM_DEV_FRESH",
        Kind::Dev,
        "`1` starts a dev profile signed out, instead of copying sign-ins from the everyday tandem.",
        Unset::Off,
        "scripts/dev/seed-dev-profile.sh",
    ),
    flag(
        "TANDEM_NO_SEED",
        Kind::Dev,
        "`1` skips seeding a worktree's `target/` from the main checkout.",
        Unset::Off,
        "scripts/dev/seed-target.sh",
    ),
    flag(
        "TANDEM_DISK_FREE_GB",
        Kind::Dev,
        "Free space below which `clean-stale.sh` frees build folders.",
        Unset::Means("60"),
        "scripts/dev/clean-stale.sh",
    ),
    flag(
        "TANDEM_STALE_DAYS",
        Kind::Dev,
        "Days idle before a worktree's build folder counts as stale.",
        Unset::Means("3"),
        "scripts/dev/clean-stale.sh",
    ),
    flag(
        "TANDEM_SEED",
        Kind::Dev,
        "Seeds the session round trip test.",
        Unset::Means("Random"),
        "crates/tandem-ui-mac/tests/session_round_trip/main.rs",
    ),
    flag(
        "TANDEM_WRITE_PROFILE",
        Kind::Dev,
        "Writes the profile upgrade test's sample profile to this folder.",
        Unset::Means("No profile written"),
        "crates/tandem-ui-mac/tests/profile_upgrade.rs",
    ),
    flag(
        "TANDEM_BENCH_URL",
        Kind::Dev,
        "The fixture server the forms check uses.",
        Unset::Means("`http://127.0.0.1:8740`"),
        "scripts/check/forms-check.sh",
    ),
];

/// Where the tables in `docs/flags.md` start and end.
pub const DOC_START: &str =
    "<!-- flags:start. Written by `just flags-doc` from tandem-core/src/flags.rs. -->";
/// See [`DOC_START`].
pub const DOC_END: &str = "<!-- flags:end -->";

/// The tables `docs/flags.md` shows, one per kind, from [`ALL`].
#[must_use]
pub fn doc_tables() -> String {
    let mut out = String::new();
    for kind in Kind::ALL {
        out.push_str(&format!("\n### {}\n\n", kind.heading()));
        out.push_str("| Variable | What it does | Unset | Read in |\n");
        out.push_str("| --- | --- | --- | --- |\n");
        for f in ALL.iter().filter(|f| f.kind == kind) {
            let unset = match f.unset {
                Unset::On => "On",
                Unset::Off => "Off",
                Unset::Means(text) => text,
            };
            out.push_str(&format!(
                "| `{}` | {} | {} | `{}` |\n",
                f.name, f.what, unset, f.read_in
            ));
        }
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use super::*;

    /// Words that look like a variable but are not one.
    const NOT_VARIABLES: &[&str] = &["TANDEM_VAR"];

    /// Folders and files whose code or scripts may read a variable.
    const SCANNED: &[&str] = &["apps", "crates", "bench/runner", "scripts", "justfile"];

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn this_file() -> PathBuf {
        repo().join("crates/tandem-core/src/flags.rs")
    }

    fn walk(path: &Path, files: &mut Vec<PathBuf>) {
        if path.is_file() {
            files.push(path.to_path_buf());
            return;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            walk(&p, files);
        }
    }

    /// Every `TANDEM_*` word in `text`.
    fn names_in(text: &str) -> Vec<String> {
        let bytes = text.as_bytes();
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(at) = text[from..].find("TANDEM_") {
            let start = from + at;
            from = start + "TANDEM_".len();
            let before = start.checked_sub(1).map(|i| bytes[i]);
            if before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
                continue;
            }
            let rest = &text[from..];
            let len = rest
                .bytes()
                .take_while(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
                .count();
            let name = text[start..from + len].trim_end_matches('_');
            if name.len() > "TANDEM_".len() {
                found.push(name.to_owned());
            }
        }
        found
    }

    /// Each name the scanned files mention, with the first file that does.
    fn used() -> std::collections::BTreeMap<String, PathBuf> {
        let mut files = Vec::new();
        for p in SCANNED {
            walk(&repo().join(p), &mut files);
        }
        let skip = this_file().canonicalize().ok();
        let mut used = std::collections::BTreeMap::new();
        for file in files {
            if file.canonicalize().ok() == skip {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            for name in names_in(&text) {
                used.entry(name).or_insert_with(|| file.clone());
            }
        }
        used
    }

    #[test]
    fn switches_read_one_and_zero_only() {
        assert_eq!(parse_switch(Some("1")), Some(true));
        assert_eq!(parse_switch(Some(" 1\n")), Some(true));
        assert_eq!(parse_switch(Some("0")), Some(false));
        for other in ["true", "on", "off", "false", "yes", ""] {
            assert_eq!(parse_switch(Some(other)), None, "{other}");
        }
        assert_eq!(parse_switch(None), None);
    }

    #[test]
    fn finds_names_but_not_prefixes() {
        let text = r#"x TANDEM_PROFILE=1 "TANDEM_" MY_TANDEM_X TANDEM_A_ $TANDEM_B"#;
        assert_eq!(names_in(text), ["TANDEM_PROFILE", "TANDEM_A", "TANDEM_B"]);
    }

    #[test]
    fn names_are_unique_and_well_formed() {
        let mut seen = BTreeSet::new();
        for f in ALL {
            assert!(seen.insert(f.name), "{} is listed twice", f.name);
            assert_eq!(names_in(f.name), [f.name], "{} is not a plain name", f.name);
            assert!(!f.what.is_empty() && f.what.ends_with('.'), "{}", f.name);
        }
    }

    #[test]
    fn every_variable_in_the_code_is_listed() {
        let missing: Vec<String> = used()
            .into_iter()
            .filter(|(name, _)| find(name).is_none() && !NOT_VARIABLES.contains(&name.as_str()))
            .map(|(name, file)| format!("{name} in {}", file.display()))
            .collect();
        assert!(
            missing.is_empty(),
            "add these to crates/tandem-core/src/flags.rs, then run `just flags-doc`: {missing:#?}"
        );
    }

    #[test]
    fn every_listed_variable_is_read_somewhere() {
        let used = used();
        let unused: Vec<&str> = ALL
            .iter()
            .map(|f| f.name)
            .filter(|n| !used.contains_key(*n))
            .collect();
        assert!(
            unused.is_empty(),
            "nothing reads these any more. Remove them from crates/tandem-core/src/flags.rs and run `just flags-doc`: {unused:?}"
        );
    }

    #[test]
    fn every_read_in_file_names_the_variable() {
        for f in ALL {
            let text = std::fs::read_to_string(repo().join(f.read_in)).unwrap_or_default();
            assert!(
                text.contains(f.name),
                "{} does not name {}",
                f.read_in,
                f.name
            );
        }
    }

    fn doc_path() -> PathBuf {
        repo().join("docs/flags.md")
    }

    /// `docs/flags.md` with its tables written from [`ALL`].
    fn written_doc() -> Option<String> {
        let doc = std::fs::read_to_string(doc_path()).ok()?;
        let (head, rest) = doc.split_once(DOC_START)?;
        let (_, tail) = rest.split_once(DOC_END)?;
        Some(format!(
            "{head}{DOC_START}\n{}{DOC_END}{tail}",
            doc_tables()
        ))
    }

    #[test]
    fn the_doc_matches_the_list() {
        let doc = std::fs::read_to_string(doc_path()).unwrap_or_default();
        let written = written_doc();
        assert!(
            written.is_some(),
            "docs/flags.md has lost its flags markers"
        );
        assert!(
            written.as_deref() == Some(doc.as_str()),
            "docs/flags.md is out of date. Run `just flags-doc`"
        );
    }

    /// Writes the tables in `docs/flags.md`. `just flags-doc` runs it.
    #[test]
    #[ignore = "writes docs/flags.md. Run it with `just flags-doc`"]
    fn write_doc() -> std::io::Result<()> {
        let written = written_doc().ok_or_else(|| std::io::Error::other("no flags markers"))?;
        std::fs::write(doc_path(), written)
    }
}
