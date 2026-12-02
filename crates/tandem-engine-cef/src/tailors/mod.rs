//! Tailors: CSS and JavaScript the human approved, put on every page of their sites.
//! See `docs/adr/0050-tailors-fit-a-site-to-you.md`.
//!
//! The app hands the engine the set to apply with [`set`]. A new browser carries the
//! set in its extra info, which every renderer process for it reads, so tailors go in
//! when a page's context is made, before its scripts run and before it paints. A change
//! goes out at once to every live browser. Extra info is fixed when a browser is made,
//! so each main frame load start sends the set again. A renderer that held an old set
//! then applies the new one late. Only the top frame is tailored.
//!
//! The pure part, which builds the page's JavaScript, is in `script`. The renderer side
//! is in `renderer`.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

pub(crate) mod script;

#[cfg(all(feature = "cef", target_os = "macos"))]
mod browser;
#[cfg(feature = "cef")]
pub(crate) mod renderer;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub use browser::set;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use browser::{add_extra_info, enabled, on_load_start, preview_css, reload_without};

/// The extra info key holding the set as JSON.
pub(crate) const EXTRA_KEY: &str = "tandem.tailors";

/// The process message carrying a new set, as JSON in its first argument.
pub(crate) const SET_MESSAGE: &str = "tandem.tailors";

/// The process message that makes a browser's next page load without tailors.
pub(crate) const SKIP_MESSAGE: &str = "tandem.tailors.skip";
