//! Pointer input for agents: click, hover, drag and scroll, as plain data.
//!
//! Nothing here talks to Chromium. Each part turns what the page reported into the
//! next DevTools input to send, so the rules can be tested without CEF:
//!
//! - [`geometry`]: where on a node to point, from its content quads or box model.
//! - [`hit`]: whether the node under that point is the target, or what covers it.
//! - [`mouse`]: buttons, modifiers and the mouse events for a click or a hover.
//! - [`wheel`]: wheel deltas for a scroll, and the scroll position as a percentage.
//! - [`drag`]: the steps of a drag, HTML5 drag and drop or a plain pointer drag.
//! - [`settle`]: when the page has settled after an action.
// The DevTools handler that sends these lands with the action contract (ADR 0027).
#![allow(dead_code)]

pub(crate) mod drag;
pub(crate) mod geometry;
pub(crate) mod hit;
pub(crate) mod mouse;
pub(crate) mod settle;
pub(crate) mod wheel;
