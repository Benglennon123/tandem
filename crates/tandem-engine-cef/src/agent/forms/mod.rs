//! Keyboard and form input for agents: type, press a key, fill, select and upload.
//!
//! The pure parts build DevTools parameters and read their results, so the rules are
//! tested without CEF:
//!
//! - [`keys`]: the key name table, with code and virtual key code per key.
//! - [`chord`]: chords such as `Control+A`, and the key events that press one.
//! - [`text`]: getting a field ready for `type_text`, on inputs, textareas and
//!   `contenteditable`.
//! - [`select`]: `select_option` on a native `<select>`.
//! - [`state`]: what a control holds, and stepping a custom slider.
//! - [`pick`]: the option of a custom combobox, listbox, radio group or menu to click.
//!
//! `act`, `fill`, `choose` and `cell` (macOS with CEF) drive them through the page's DevTools.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

#[cfg(all(feature = "cef", target_os = "macos"))]
mod act;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod cell;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod choose;
pub(crate) mod chord;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod fill;
pub(crate) mod keys;
pub(crate) mod pick;
pub(crate) mod select;
pub(crate) mod state;
pub(crate) mod text;
