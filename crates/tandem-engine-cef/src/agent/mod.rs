//! Agent pages: an agent's tab in the chrome, driven through [`tandem_engine::Page`].
//!
//! The app opens the tab and its embedded browser, then wraps the browser's handle in
//! an `AgentPage` (`page`, macOS with CEF). Actions run through the page's in-process
//! DevTools. The broker sees only `tandem-core` types.
//!
//! The pure parts, which read DevTools results and build parameters, sit in their own
//! modules and build without CEF, so their tests run in every build.
//!
//! Done so far: navigating to a URL, snapshots (`snapshot`, read by `read`), and
//! pointer input (`pointer`) and keyboard and form input (`forms`), which wait for
//! the page to settle (`settle`). Dialogs, clicks at a point and screenshots are in
//! `see`, with their pure parts in `dialogs`, `capture` and `requests`. Cross-site
//! frames in their own processes are read and driven through their own sessions
//! (`frames`). Page JavaScript the agent runs is in `evaluate`.
//! After each action the result holds what changed since the agent's last snapshot.
//! After each action that worked the broker may ask for a frame for the human's
//! replay, planned and marked in `replay`, taken in `see`. See ADR 0034.
//! Password fields are emptied when an agent gains control (`secrets`). See ADR 0050.
//! The page's console messages and requests are kept in `journal`. See ADR 0058.
//! The browser's own pages, such as `chrome://webrtc-internals`, are refused in
//! `browser_page`. See ADR 0066.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

#[cfg(all(feature = "cef", target_os = "macos"))]
mod browser_page;
pub(crate) mod capture;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod devlog;
pub(crate) mod dialogs;
pub(crate) mod evaluate;
pub(crate) mod forms;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod frames;
pub(crate) mod fresh;
pub(crate) mod inflight;
pub(crate) mod journal;
pub(crate) mod navigation;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod page;
pub(crate) mod pointer;
pub(crate) mod preview;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod read;
pub(crate) mod replay;
pub(crate) mod requests;
pub(crate) mod secrets;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod see;
pub(crate) mod settle;
pub(crate) mod signed_in;
pub(crate) mod snapshot;
pub(crate) mod steps;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod update;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub use page::AgentPage;
