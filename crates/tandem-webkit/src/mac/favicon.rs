//! The site's icon, which WebKit does not offer. The page names it, and tandem fetches
//! it without the page's cookies.

use block2::RcBlock;
use objc2::AnyThread as _;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSString, NSURL, NSURLResponse, NSURLSession,
    NSURLSessionConfiguration,
};
use objc2_web_kit::WKWebView;

use super::{WebEvent, WebEvents, page};

/// Largest icon file read, in bytes.
const LARGEST: usize = 512 * 1024;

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
            fetch(&href, events.clone());
        }
    });
}

fn fetch(href: &str, events: WebEvents) {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(href)) else {
        return;
    };
    let done = RcBlock::new(
        move |data: *mut NSData, _response: *mut NSURLResponse, _error: *mut NSError| {
            // SAFETY: the session passes null or live data.
            if let Some(png) = unsafe { data.as_ref() }.and_then(png) {
                events(WebEvent::Favicon(png));
            }
        },
    );
    // Ephemeral: no cookies sent, nothing kept on disk.
    let session = NSURLSession::sessionWithConfiguration(
        &NSURLSessionConfiguration::ephemeralSessionConfiguration(),
    );
    // SAFETY: the block may run on any thread, and holds only Send and Sync values.
    unsafe { session.dataTaskWithURL_completionHandler(&url, &done) }.resume();
    session.finishTasksAndInvalidate();
}

fn png(data: &NSData) -> Option<Vec<u8>> {
    if data.len() > LARGEST {
        return None;
    }
    let image = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), data)?;
    // SAFETY: no properties, so none has a wrong type.
    let png = unsafe {
        image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(png.to_vec())
}
