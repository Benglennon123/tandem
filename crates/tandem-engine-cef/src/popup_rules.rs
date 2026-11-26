//! Plain rules for script popups: where their window goes and what its title bar says.
//!
//! No CEF or AppKit here, so the rules are tested in every build. [`crate::popup`]
//! applies them to real windows. See ADR 0006.

// Only the macOS `cef` build calls these. The tests cover them everywhere.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use url::Url;

/// Content size for a popup that asks for none, in points.
pub(crate) const DEFAULT_SIZE: (f64, f64) = (500.0, 640.0);

/// Smallest content size a popup may ask for, in points.
const MIN_SIZE: (f64, f64) = (240.0, 160.0);

/// A rectangle in AppKit screen coordinates: points, origin at the bottom left of the
/// primary screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    /// Left edge.
    pub x: f64,
    /// Bottom edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// What the page asked for in `window.open`'s features. Web coordinates: CSS pixels,
/// origin at the top left of the primary screen. `left` and `top` place the outer
/// window. `width` and `height` size the content.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Requested {
    /// `left=`, if set.
    pub left: Option<f64>,
    /// `top=`, if set.
    pub top: Option<f64>,
    /// `width=`, if set.
    pub width: Option<f64>,
    /// `height=`, if set.
    pub height: Option<f64>,
}

/// The content size to create a popup at, in points.
pub(crate) fn content_size(req: &Requested) -> (f64, f64) {
    let width = req.width.unwrap_or(DEFAULT_SIZE.0).max(MIN_SIZE.0);
    let height = req.height.unwrap_or(DEFAULT_SIZE.1).max(MIN_SIZE.1);
    (width, height)
}

/// Where a popup window goes.
///
/// `title_bar` is the window frame's height above its content. The popup sits where
/// the page asked, or centered over the `opener` window when it asked for no place. It
/// is then kept inside `visible`, the usable area of the opener's screen, shrinking if
/// it must. `primary_height` is the primary screen's height, to flip web coordinates.
pub(crate) fn window_frame(
    req: &Requested,
    title_bar: f64,
    opener: Frame,
    visible: Frame,
    primary_height: f64,
) -> Frame {
    let (content_width, content_height) = content_size(req);
    let width = content_width.min(visible.width);
    let height = (content_height + title_bar).min(visible.height);
    let (x, y) = match (req.left, req.top) {
        (Some(left), Some(top)) => (left, primary_height - top - height),
        _ => (
            opener.x + (opener.width - width) / 2.0,
            opener.y + (opener.height - height) / 2.0,
        ),
    };
    Frame {
        x: x.clamp(visible.x, visible.x + visible.width - width),
        y: y.clamp(visible.y, visible.y + visible.height - height),
        width,
        height,
    }
}

/// The line under a popup's title: the site it shows, so the human can see who asks
/// them to sign in. Flags pages not served over https. Empty for pages with no host,
/// such as `about:blank` while the popup starts.
pub(crate) fn subtitle(url: &str) -> String {
    let Ok(url) = Url::parse(url) else {
        return String::new();
    };
    let Some(host) = url.host_str() else {
        return String::new();
    };
    if url.scheme() == "https" {
        host.to_owned()
    } else {
        format!("Not secure: {host}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Frame = Frame {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };
    const VISIBLE: Frame = Frame {
        x: 0.0,
        y: 40.0,
        width: 1440.0,
        height: 835.0,
    };
    const OPENER: Frame = Frame {
        x: 100.0,
        y: 100.0,
        width: 1200.0,
        height: 700.0,
    };

    #[test]
    fn centers_over_the_opener_when_no_place_is_asked() {
        let req = Requested {
            width: Some(500.0),
            height: Some(600.0),
            ..Requested::default()
        };
        let frame = window_frame(&req, 28.0, OPENER, VISIBLE, SCREEN.height);
        assert_eq!(
            frame,
            Frame {
                x: 450.0,
                y: 136.0,
                width: 500.0,
                height: 628.0,
            }
        );
    }

    #[test]
    fn honors_the_asked_place_in_web_coordinates() {
        let req = Requested {
            left: Some(200.0),
            top: Some(100.0),
            width: Some(400.0),
            height: Some(500.0),
        };
        let frame = window_frame(&req, 28.0, OPENER, VISIBLE, SCREEN.height);
        // Top edge 100 points below the top of the screen.
        assert_eq!(frame.x, 200.0);
        assert_eq!(frame.y + frame.height, SCREEN.height - 100.0);
    }

    #[test]
    fn stays_on_screen_and_shrinks_to_fit() {
        let req = Requested {
            left: Some(-500.0),
            top: Some(5000.0),
            width: Some(4000.0),
            height: Some(300.0),
        };
        let frame = window_frame(&req, 28.0, OPENER, VISIBLE, SCREEN.height);
        assert_eq!(frame.width, VISIBLE.width);
        assert_eq!(frame.x, VISIBLE.x);
        assert_eq!(frame.y, VISIBLE.y);
    }

    #[test]
    fn tiny_or_missing_sizes_use_sane_defaults() {
        assert_eq!(content_size(&Requested::default()), DEFAULT_SIZE);
        let tiny = Requested {
            width: Some(1.0),
            height: Some(1.0),
            ..Requested::default()
        };
        assert_eq!(content_size(&tiny), MIN_SIZE);
    }

    #[test]
    fn subtitle_names_the_site_and_flags_plain_http() {
        assert_eq!(
            subtitle("https://accounts.google.com/o/oauth2/v2/auth?x=1"),
            "accounts.google.com"
        );
        assert_eq!(subtitle("http://example.com/"), "Not secure: example.com");
        assert_eq!(subtitle("about:blank"), "");
        assert_eq!(subtitle("not a url"), "");
    }
}
