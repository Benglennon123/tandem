//! The replay of an agent tab as an MP4: each frame drawn with its mark and caption,
//! then written with AVFoundation. See ADR 0034.
//!
//! - `compose`: draws one picture, a frame fitted into the video with its mark in
//!   the accent and its caption under it. Captions are drawn on the main thread with
//!   AppKit, everything else with Core Graphics on any thread.
//! - `encode`: writes the pictures to an H.264 MP4 on a background thread.
//!
//! The card that plays it, and the files, are in `controller::replay`.

mod compose;
mod encode;

pub(crate) use compose::{Palette, caption, picture};
pub(crate) use encode::{Job, Still, write};
