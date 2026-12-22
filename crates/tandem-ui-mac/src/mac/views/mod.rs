//! The custom view classes the chrome is built from, and its window class.
//!
//! - [`EventView`] forwards pointer, scroll and resize events to a Rust closure.
//!   It draws nothing.
//! - [`Surface`] is a layer-backed view whose background, corner radius and
//!   shadow follow a [`Fill`] of brand tokens. It resolves colors in `updateLayer`, so light
//!   and dark mode switch without redrawing anything else.
//!
//! - [`BrowserWindow`] can become key without a title bar.
//! - [`ClickPanel`] hands clicks on its buttons to its event view before its
//!   title bar can take them.
//!
//! Both views are flipped, so frames use the model's top-left origin.

mod click_panel;
mod event_view;
mod glow;
mod hit;
mod surface;
mod window;

pub(crate) use self::click_panel::ClickPanel;
pub(crate) use self::event_view::{EventView, Handler, Pointer, ScrollPhase, Source, ViewEvent};
pub(crate) use self::hit::answer as hit_answer;
pub(crate) use self::surface::{Fill, Outline, PressAt, Surface};
pub(crate) use self::window::BrowserWindow;
