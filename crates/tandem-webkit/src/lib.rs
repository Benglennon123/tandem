//! WebKit pages for the streaming sites Chromium cannot play in tandem.
//!
//! tandem has no Widevine agreement, so protected media does not play in Chromium.
//! WebKit ships with macOS and plays it through Apple's FairPlay. This crate owns:
//! - [`sites`], the short list of sites that open in WebKit,
//! - [`moves`], what a WebKit page does with a link, a redirect or a new window,
//! - [`pip`], the script behind picture in picture,
//! - [`track`], the song a page plays and its controls,
//! - [`user_agent`] and [`failure`], what a page tells sites and what went wrong,
//! - [`store_id`], which WebKit data store holds a profile's sign-ins,
//! - `mac`, the page itself: a `WKWebView` in a view the app owns.
//!
//! It knows nothing of the broker. Agents never drive a WebKit page. The app decides
//! which tab gets one. See "DRM" in `docs/media.md`.

// Every WebKit call is an Objective-C message, which objc2 marks unsafe.
#![cfg_attr(target_os = "macos", allow(unsafe_code))]

pub mod failure;
#[cfg(target_os = "macos")]
mod mac;
pub mod moves;
pub mod pip;
pub mod sites;
pub mod store_id;
pub mod track;
pub mod user_agent;

#[cfg(target_os = "macos")]
pub use mac::{SavedPage, Store, WebEvent, WebEvents, WebPage, supported};
