//! The calls tandem's docked DevTools make of their embedder that tandem must act
//! on: where the page goes, docking, close, bring forward, and opening a link.
//!
//! Chromium's own embedder bindings answer everything else, such as settings. The
//! host script in [`crate::devtools_host`] passes these few on as
//! `{"method": ..., "params": [...]}`. Pure, so they are tested without CEF. See
//! `devtools_bridge` for the socket and ADR 0077.

use serde::Deserialize;
use serde_json::Value;

/// One call from the host script.
#[derive(Debug, Deserialize)]
struct Call {
    method: String,
    #[serde(default)]
    params: Vec<Value>,
}

/// The page's place in the DevTools frontend, in its CSS pixels from its top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageBounds {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// What a call asks of the app.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    /// Put the page here.
    Bounds(PageBounds),
    /// Dock DevTools beside the page, or put them in a window of their own.
    Docked(bool),
    /// Close DevTools.
    Close,
    /// Bring DevTools forward.
    Front,
    /// Open this address in a new tab.
    Open(String),
}

/// Reads one call. `None` for anything tandem does not act on.
pub(crate) fn read(raw: &[u8]) -> Option<Action> {
    let call: Call = serde_json::from_slice(raw).ok()?;
    let param = call.params.first();
    match call.method.as_str() {
        "setInspectedPageBounds" => param.and_then(bounds).map(Action::Bounds),
        "setIsDocked" => param.and_then(Value::as_bool).map(Action::Docked),
        "closeWindow" => Some(Action::Close),
        "bringToFront" => Some(Action::Front),
        "openInNewTab" => param
            .and_then(Value::as_str)
            .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
            .map(|url| Action::Open(url.to_owned())),
        _ => None,
    }
}

/// The frontend says the page is one pixel by one before its own layout has run.
/// Mobile emulation that starts on a page that size keeps the zoom fitted to it
/// once the page grows, so the page would sit at 4x. The page keeps its place
/// until real bounds come.
const PLACEHOLDER: f64 = 1.0;

fn bounds(value: &Value) -> Option<PageBounds> {
    let n = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
    };
    let bounds = PageBounds {
        x: n("x")?,
        y: n("y")?,
        width: n("width")?.max(0.0),
        height: n("height")?.max(0.0),
    };
    let placeholder = bounds.width <= PLACEHOLDER && bounds.height <= PLACEHOLDER;
    (!placeholder).then_some(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_and_docking_are_read() {
        assert_eq!(
            read(br#"{"method":"setInspectedPageBounds","params":[{"x":0,"y":30,"width":600,"height":-4}]}"#),
            Some(Action::Bounds(PageBounds {
                x: 0.0,
                y: 30.0,
                width: 600.0,
                height: 0.0
            }))
        );
        assert_eq!(
            read(br#"{"method":"setIsDocked","params":[false]}"#),
            Some(Action::Docked(false))
        );
        assert_eq!(
            read(br#"{"method":"closeWindow","params":[]}"#),
            Some(Action::Close)
        );
        assert_eq!(read(br#"{"method":"bringToFront"}"#), Some(Action::Front));
    }

    #[test]
    fn the_placeholder_size_is_skipped() {
        assert_eq!(
            read(br#"{"method":"setInspectedPageBounds","params":[{"x":0,"y":67,"width":1,"height":1}]}"#),
            None
        );
        assert!(
            read(br#"{"method":"setInspectedPageBounds","params":[{"x":0,"y":0,"width":0,"height":400}]}"#)
                .is_some()
        );
    }

    #[test]
    fn only_web_addresses_open_in_a_tab() {
        assert_eq!(
            read(br#"{"method":"openInNewTab","params":["https://web.dev"]}"#),
            Some(Action::Open("https://web.dev".into()))
        );
        assert_eq!(
            read(br#"{"method":"openInNewTab","params":["file:///etc/passwd"]}"#),
            None
        );
    }

    #[test]
    fn anything_else_is_ignored() {
        assert_eq!(
            read(br#"{"method":"setInspectedPageBounds","params":[{"x":1}]}"#),
            None
        );
        assert_eq!(read(br#"{"method":"recordClick","params":[]}"#), None);
        assert_eq!(read(b"junk"), None);
    }
}
