//! Native macOS browser chrome for tandem.
//!
//! This crate owns the visible browser frame: the vertical tab sidebar, spaces,
//! the floating command bar and compact mode. It does not own page content.
//!
//! It has two layers:
//!
//! - [`model`] is plain Rust. Spaces, tabs, sidebar state, command bar state,
//!   fuzzy matching, shortcuts and geometry. It compiles and is tested on every
//!   platform.
//! - `mac` holds the AppKit views, built on objc2 and driven by the model. It
//!   exists only when `target_os = "macos"`. Other platforms get the model alone.
//!
//! [`store`] saves the session to the profile and loads it on launch.
//!
//! Page content plugs in through `mac::ContentSource`, which hands the chrome
//! one `NSView` per tab. A placeholder source ships here. The CEF browser view
//! replaces it later.

pub mod error;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod model;
pub mod store;
pub mod tokens;

pub use error::UiMacError;
