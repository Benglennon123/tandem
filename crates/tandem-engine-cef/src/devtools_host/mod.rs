//! Hooks the embedder of tandem's docked DevTools.
//!
//! Chromium gives the DevTools page Chrome's own embedder bindings, which keep its
//! settings and let it dock itself, but tell no one where the page goes. The
//! DevTools browser is flagged in its extra info. Its renderer gives the DevTools
//! page `host.js` as its script context is made, before any of its own scripts,
//! which passes those calls to tandem. They are read in
//! [`crate::devtools_embedder`]. See ADR 0080.

pub(crate) mod renderer;

use cef::*;

/// Extra info key that flags the DevTools browser.
const EXTRA_KEY: &str = "tandem.devtools_host";

/// The host script.
const SCRIPT: &str = include_str!("host.js");

/// Flags a new DevTools browser so its renderer installs the host.
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>) {
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_bool(Some(&CefString::from(EXTRA_KEY)), 1);
    }
}
