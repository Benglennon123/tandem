//! Keyboard and form input for agent tabs, as DevTools protocol parameters.
//!
//! Everything here is pure: it builds the parameters of `Input.dispatchKeyEvent`,
//! `Input.insertText` and `Runtime.callFunctionOn`, and reads their results. The
//! DevTools handler in `embed/devtools.rs` sends them. No call here takes the window's
//! focus.
//!
//! - [`keys`]: the key name table, with code and virtual key code per key.
//! - [`chord`]: chords such as `Control+A`, and the key events that press one.
//! - [`text`]: `type_text` on inputs, textareas and `contenteditable`.
//! - [`select`]: `select_option` on a native `<select>`.

pub mod chord;
pub mod keys;
pub mod select;
pub mod text;
