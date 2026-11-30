//! Pointer input for agents: click, hover, drag and scroll.
//!
//! The pure parts turn what the page reported into the next DevTools input to send,
//! so the rules are tested without CEF:
//!
//! - [`geometry`]: where on a node to point, from its content quads or box model.
//! - [`hit`]: whether the node under that point is the target, or what covers it.
//! - [`mouse`]: buttons, modifiers and the mouse events for a click or a hover.
//! - [`wheel`]: wheel deltas for a scroll, and the scroll position as a percentage.
//! - [`drag`]: the steps of a drag, HTML5 drag and drop or a plain pointer drag.
//! - [`reply`]: reading DevTools replies, and the functions run on nodes.
//!
//! `act` and `scroll` (macOS with CEF) drive them through the page's DevTools.
//! `under` names what a click at a point would press, for the broker's approvals.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

#[cfg(all(feature = "cef", target_os = "macos"))]
mod act;
pub(crate) mod drag;
pub(crate) mod geometry;
pub(crate) mod hit;
pub(crate) mod mouse;
pub(crate) mod reply;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod scroll;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod under;
pub(crate) mod wheel;
