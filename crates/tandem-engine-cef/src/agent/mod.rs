//! Agent pages: an agent's tab in the chrome, driven through [`tandem_engine::Page`].
//!
//! The app opens the tab and its embedded browser, then wraps the browser's handle in
//! an `AgentPage` (`page`, macOS with CEF). Actions run through the page's in-process
//! DevTools. The broker sees only `tandem-core` types.
//!
//! The pure parts, which read DevTools results and build parameters, sit in their own
//! modules and build without CEF, so their tests run in every build.
//!
//! Done so far: navigating to a URL. Other actions and snapshots return
//! [`tandem_engine::EngineError::Unsupported`] until they land.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

pub(crate) mod navigation;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod page;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub use page::AgentPage;
