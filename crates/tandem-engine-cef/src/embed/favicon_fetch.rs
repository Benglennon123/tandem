//! Finds and downloads a page's favicon as PNG bytes.

use super::*;
use crate::favicon::IconRequest;

/// Largest favicon edge to fetch, in pixels. Twice the 16 point row icon, for Retina.
pub(super) const FAVICON_PX: u32 = 32;

/// Favicon URLs for the page showing now. See [`IconRequest`].
pub(super) type FaviconRequest = Arc<Mutex<IconRequest>>;

wrap_string_visitor! {
    pub(super) struct IconLinkVisitor {
        browser: Browser,
        page: String,
        current: FaviconRequest,
        events: PageEvents,
    }

    impl CefStringVisitor {
        fn visit(&self, string: Option<&CefString>) {
            let html = string.map(CefString::to_string).unwrap_or_default();
            let urls = crate::favicon::candidates(&html, &self.page);
            if urls.is_empty() {
                return;
            }
            {
                let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
                // The page reported its own icons, or went to another site, while
                // the source was read. A single-page app's own URL change is fine.
                let moved = self.browser.main_frame().is_none_or(|f| {
                    !crate::favicon::same_origin(&CefString::from(&f.url()).to_string(), &self.page)
                });
                if !current.is_empty() || moved {
                    return;
                }
                current.set(&self.page, urls.clone());
            }
            fetch_favicon(&self.browser, urls, 0, self.current.clone(), self.events.clone());
        }
    }
}

/// Downloads `urls[index]` and reports it as a [`PageEvent::Favicon`]. Tries the
/// next URL when one fails.
pub(super) fn fetch_favicon(
    browser: &Browser,
    urls: Vec<String>,
    index: usize,
    current: FaviconRequest,
    events: PageEvents,
) {
    let Some(next) = urls.get(index) else {
        return;
    };
    let Some(host) = browser.host() else {
        return;
    };
    let url = CefString::from(next.as_str());
    let mut callback = FaviconCallback::new(browser.clone(), urls, index, current, events);
    host.download_image(Some(&url), 1, FAVICON_PX, 0, Some(&mut callback));
}

wrap_download_image_callback! {
    pub(super) struct FaviconCallback {
        browser: Browser,
        urls: Vec<String>,
        index: usize,
        current: FaviconRequest,
        events: PageEvents,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: i32,
            image: Option<&mut Image>,
        ) {
            let stale = !self
                .current
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_current(&self.urls);
            if stale {
                tracing::debug!(url = self.urls.get(self.index).map(String::as_str), "favicon stale, dropped");
                return;
            }
            if let Some(png) = image.and_then(|i| png_bytes(i)) {
                tracing::debug!(url = self.urls.get(self.index).map(String::as_str), "favicon arrived");
                (self.events)(PageEvent::Favicon(png));
                return;
            }
            tracing::debug!(
                url = self.urls.get(self.index).map(String::as_str),
                status = http_status_code,
                "favicon failed, trying next"
            );
            fetch_favicon(
                &self.browser,
                self.urls.clone(),
                self.index + 1,
                self.current.clone(),
                self.events.clone(),
            );
        }
    }
}

/// Encodes the image as PNG at Retina scale. `None` for an empty image.
pub(super) fn png_bytes(image: &Image) -> Option<Vec<u8>> {
    if image.is_empty() != 0 {
        return None;
    }
    // CEF returns nothing unless it can write the pixel size out.
    let (mut width, mut height) = (0, 0);
    let data = image.as_png(2.0, 1, Some(&mut width), Some(&mut height))?;
    let mut bytes = vec![0u8; data.size()];
    let read = data.data(Some(&mut bytes), 0);
    bytes.truncate(read);
    (!bytes.is_empty()).then_some(bytes)
}
