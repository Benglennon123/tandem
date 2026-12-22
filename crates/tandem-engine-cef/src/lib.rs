//! CEF: Chromium runs every tab, the human's and the agents'.
//!
//! Without the `cef` feature this crate is a stub that links no Chromium, which keeps
//! default workspace builds CEF free. Its pure parts, such as [`download`] naming and
//! the DevTools wire format, build and test either way.
//!
//! With the `cef` feature it embeds Chromium through cef-rs:
//! - [`runtime`] owns process startup, the CEF message loop and shutdown,
//! - `embed` (macOS) puts a browser inside a view the app owns: every tab in the
//!   native chrome, the human's and the agents',
//! - `agent` (macOS) drives an agent's tab as a [`tandem_engine::Page`], through the
//!   browser and its in-process DevTools (`embed::devtools`),
//! - `popup` (macOS) gives script popups, such as OAuth sign-in, their own window,
//! - `media` watches whether a visible page plays sound, and [`pip`] shows its video
//!   in a floating window,
//! - `embed::download` (macOS) saves downloads to `~/Downloads`, named by [`download`],
//! - `tools` (macOS) zooms, prints and opens DevTools, and `context_menu` shows the
//!   right click menu as a native `NSMenu`,
//! - `prompts` (macOS) turns JavaScript dialogs and permission requests into prompts the
//!   app draws over the tab, and `notify` carries web notifications out of the page.
//! - [`private::PrivateContext`] is the in-memory request context private windows share.
//! - [`profile::ProfileContext`] is the on-disk request context of one named profile.
//! - [`filter`] is the hook the app sets to block requests and hide parts of pages.
//! - [`renderer_sites`] says which sites each renderer process hosts, for memory.

// cef-rs is a thin FFI binding. Its wrapper macros and the macOS `NSApplication`
// subclass that CEF requires both expand to `unsafe` code. Only the `cef` build needs it.
#![cfg_attr(feature = "cef", allow(unsafe_code))]

pub mod agent;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub mod ahead;
mod browser_slot;
#[cfg(feature = "cef")]
mod browsers;
mod cdp;
mod cef_patches;
#[cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]
mod closing;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod context_menu;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod devtools_bridge;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub mod devtools_embedder;
#[cfg(feature = "cef")]
mod devtools_host;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod devtools_undo;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod devtools_wire;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod docked_devtools;
pub mod download;
pub(crate) mod drm;
pub mod edge;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod embed;
pub(crate) mod favicon;
pub(crate) mod file_name;
pub mod filter;
#[cfg(feature = "cef")]
mod frame_check;
#[cfg(any(test, feature = "cef"))]
pub(crate) mod frame_guard;
pub(crate) mod fullscreen_key;
pub(crate) mod hang_watch;
pub mod history_step;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod input_watch;
pub mod keychain;
#[cfg(any(test, feature = "cef"))]
pub(crate) mod languages;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod link_ahead;
pub mod live;
pub(crate) mod load_timing;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod mac;
pub(crate) mod media;
pub(crate) mod menu_items;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod mobile_agent;
pub mod nearby_sign_in;
pub(crate) mod new_page;
#[cfg(feature = "cef")]
mod notify;
pub mod page_timing;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod page_transitions;
#[cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]
pub mod passkey_gate;
#[cfg(feature = "cef")]
pub mod passkeys;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod password_memory;
pub mod passwords;
// Only the macOS `cef` build turns it on. Its pure parts are tested everywhere.
#[cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]
mod fedcm;
#[cfg(feature = "cef")]
mod page_read;
pub mod pip;
pub mod place;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod popup;
mod popup_rules;
#[cfg(feature = "cef")]
pub mod preconnect;
#[cfg(feature = "cef")]
pub mod pressure;
#[cfg(feature = "cef")]
pub mod private;
#[cfg(feature = "cef")]
pub mod profile;
mod profile_dirs;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod prompts;
pub(crate) mod quit;
#[cfg(feature = "cef")]
mod renderer_pid;
#[cfg(feature = "cef")]
mod renderer_ping;
pub mod renderer_sites;
pub(crate) mod requests;
#[cfg(feature = "cef")]
pub mod runtime;
#[cfg(feature = "cef")]
mod screen_reader;
pub(crate) mod scroll_timing;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod share_renderers;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod shared_worker_process;
pub(crate) mod shutdown_watch;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod sign_in_guard;
#[cfg(feature = "cef")]
mod sigterm;
pub(crate) mod site;
pub(crate) mod start_page;
#[cfg(feature = "cef")]
mod startup;
#[cfg(feature = "cef")]
mod stray;
pub(crate) mod switches;
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod video_capture_release;
pub use switches::back_forward_cache_size_now;
pub mod tailors;
pub(crate) mod targets;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod tools;
pub(crate) mod widevine;

/// Errors from starting or running the CEF runtime.
#[derive(Debug, thiserror::Error)]
pub enum CefError {
    /// The current executable path could not be read.
    #[error("cannot find the current executable: {0}")]
    CurrentExe(#[from] std::io::Error),
    /// The CEF framework is not where an app bundle would put it.
    #[error("CEF framework not found at {0}. Run the shell from its app bundle (`just shell`).")]
    FrameworkMissing(std::path::PathBuf),
    /// The CEF framework exists but could not be loaded.
    #[error("failed to load the CEF framework at {0}")]
    FrameworkLoad(std::path::PathBuf),
    /// The process command line could not be handed to CEF.
    #[error("failed to read the process command line")]
    CommandLine,
    /// The app was started as one of Chromium's helper processes, which have their own
    /// sandboxed executables.
    #[error("the app does not run as a Chromium helper process")]
    Subprocess,
    /// `cef_initialize` returned failure.
    #[error("CEF failed to initialize")]
    Initialize,
}
