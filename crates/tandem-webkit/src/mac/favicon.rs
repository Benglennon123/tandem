//! The site's icon, which WebKit does not offer. The page names it, and tandem fetches
//! it without the page's cookies.

use objc2_web_kit::WKWebView;

use super::{WebEvent, WebEvents, page, picture};

/// Finds a bitmap icon, the largest the page declares up to 64 pixels.
const FIND: &str = r#"(() => {
  const size = l => parseInt(l.sizes?.[0] ?? "", 10) || 16;
  const icons = [...document.querySelectorAll('link[rel~="icon"][href]')]
    .filter(l => l.href.startsWith("https:") && !/\.svg(\?|$)/.test(l.href) && l.type !== "image/svg+xml")
    .sort((a, b) => (size(b) <= 64) - (size(a) <= 64) || size(b) - size(a));
  return icons[0]?.href ?? new URL("/favicon.ico", location.origin).href;
})()"#;

/// Looks for the page's icon and reports it as [`WebEvent::Favicon`].
pub(super) fn find(web: &WKWebView, events: WebEvents) {
    page::read(web, FIND, move |href| {
        if href.starts_with("https://") {
            let events = events.clone();
            picture::fetch(&href, move |png| {
                if let Some(png) = png {
                    events(WebEvent::Favicon(png));
                }
            });
        }
    });
}
