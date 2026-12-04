//! A page's place: how far it was scrolled, kept so a tab that unloads comes back
//! where the human left it.
//!
//! When a tab leaves the screen the browser asks its main frame for its scroll
//! position ([`ASK_MESSAGE`]), and the renderer answers from inside the page
//! ([`PLACE_MESSAGE`]). The app keeps the answer. When the tab loads again after an
//! unload, the new document scrolls back once it has grown tall enough. See
//! `embed::place` for the browser side and docs/performance.md.

/// Process message the browser sends a main frame as its tab is hidden. No arguments.
#[cfg(feature = "cef")]
pub(crate) const ASK_MESSAGE: &str = "tandem.place?";

/// Process message the renderer answers with: the page URL, then the scroll offset
/// as two doubles.
#[cfg(feature = "cef")]
pub(crate) const PLACE_MESSAGE: &str = "tandem.place";

/// Read inside the page. A string, so the renderer needs no array handling.
#[cfg(feature = "cef")]
const READ_SCRIPT: &str = "scrollX + ',' + scrollY";

/// How far down a page was scrolled, in CSS pixels, and on which URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The page's URL when it was read. The place applies only to the same URL.
    pub url: String,
    /// Horizontal scroll offset, in whole pixels.
    pub x: i32,
    /// Vertical scroll offset, in whole pixels.
    pub y: i32,
}

impl Place {
    /// A place worth keeping: scrolled at all, with sane numbers. A page at its top
    /// needs nothing restored.
    #[cfg_attr(not(feature = "cef"), allow(dead_code))]
    pub(crate) fn new(url: String, x: f64, y: f64) -> Option<Self> {
        let whole = |v: f64| {
            // Checked finite and in range first, so the cast cannot truncate.
            #[allow(clippy::cast_possible_truncation)]
            (v.is_finite() && (0.0..1e7).contains(&v)).then(|| v.round() as i32)
        };
        let (x, y) = (whole(x)?, whole(y)?);
        if (x == 0 && y == 0) || url.is_empty() {
            return None;
        }
        Some(Self { url, x, y })
    }

    /// The script that scrolls a newly committed document back to this place.
    ///
    /// The document is still loading, so it tries once the DOM is ready, then again
    /// while the page grows, for about three seconds. It stops at once if the human
    /// scrolls, clicks or types, so it never fights them.
    #[cfg_attr(not(feature = "cef"), allow(dead_code))]
    pub(crate) fn restore_script(&self) -> String {
        format!(
            "(() => {{\
              const x = {x}, y = {y};\
              let tries = 0, stop = false;\
              const quit = () => {{ stop = true; }};\
              for (const e of ['wheel', 'touchstart', 'keydown', 'mousedown']) {{\
                addEventListener(e, quit, {{ once: true, capture: true, passive: true }});\
              }}\
              const go = () => {{\
                if (stop) return;\
                scrollTo(x, y);\
                if (Math.abs(scrollY - y) > 2 && ++tries < 12) setTimeout(go, 250);\
              }};\
              if (document.readyState === 'loading') {{\
                addEventListener('DOMContentLoaded', go, {{ once: true }});\
              }} else {{\
                go();\
              }}\
            }})();",
            x = self.x,
            y = self.y,
        )
    }
}

/// Parses the page's answer to the read script.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
fn parse(text: &str) -> Option<(f64, f64)> {
    let (x, y) = text.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// Renderer side: answers the browser's question from inside the main frame.
/// Returns true if the message was one.
#[cfg(feature = "cef")]
pub(crate) fn on_process_message(
    frame: Option<&cef::Frame>,
    message: Option<&cef::ProcessMessage>,
) -> bool {
    use cef::*;
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != ASK_MESSAGE {
        return false;
    }
    let Some(frame) = frame.filter(|f| f.is_main() != 0) else {
        return true;
    };
    let Some(context) = frame.v8_context() else {
        return true;
    };
    if context.is_valid() == 0 || context.enter() == 0 {
        return true;
    }
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(READ_SCRIPT)),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
    let text = retval
        .filter(|v| v.is_string() != 0)
        .map(|v| CefString::from(&v.string_value()).to_string());
    context.exit();
    let Some((x, y)) = text.as_deref().and_then(parse) else {
        return true;
    };
    let Some(mut answer) = process_message_create(Some(&CefString::from(PLACE_MESSAGE))) else {
        return true;
    };
    if let Some(list) = answer.argument_list() {
        list.set_string(0, Some(&CefString::from(&frame.url())));
        list.set_double(1, x);
        list.set_double(2, y);
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut answer));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pages_answer() {
        assert_eq!(parse("0,1520.5"), Some((0.0, 1520.5)));
        assert_eq!(parse("nope"), None);
        assert_eq!(parse("1,"), None);
    }

    #[test]
    fn keeps_only_a_scrolled_page() {
        let url = || "https://example.com/".to_owned();
        assert!(Place::new(url(), 0.0, 0.0).is_none());
        assert!(Place::new(url(), 0.0, 0.4).is_none());
        assert!(Place::new(url(), 0.0, 1e9).is_none());
        assert!(Place::new(url(), 0.0, f64::NAN).is_none());
        assert!(Place::new(url(), -5.0, 300.0).is_none());
        assert!(Place::new(String::new(), 0.0, 300.0).is_none());
        assert_eq!(
            Place::new(url(), 0.0, 300.4),
            Some(Place {
                url: url(),
                x: 0,
                y: 300
            })
        );
    }

    #[test]
    fn restore_script_holds_whole_numbers() {
        let place = Place::new("https://example.com/".to_owned(), 0.0, 1520.6).unwrap();
        let script = place.restore_script();
        assert!(script.contains("const x = 0, y = 1521;"));
        assert!(script.contains("scrollTo(x, y)"));
    }
}
