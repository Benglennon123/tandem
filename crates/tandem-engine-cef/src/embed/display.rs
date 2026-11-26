//! Display handler: titles, addresses and favicon changes.

use super::*;

wrap_display_handler! {
    pub(super) struct EmbedDisplayHandler {
        events: PageEvents,
        favicon: FaviconRequest,
    }

    impl DisplayHandler {
        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            let urls: Vec<String> = icon_urls
                .map(|list| list.clone().into_iter().filter(|u| !u.is_empty()).collect())
                .unwrap_or_default();
            let Some(browser) = browser.filter(|_| !urls.is_empty()) else {
                return;
            };
            *self.favicon.lock().unwrap_or_else(PoisonError::into_inner) = urls.clone();
            fetch_favicon(browser, urls, 0, self.favicon.clone(), self.events.clone());
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let Some(title) = title {
                (self.events)(PageEvent::Title(title.to_string()));
            }
        }

        fn on_address_change(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            let main = frame.is_some_and(|f| f.is_main() != 0);
            if let (true, Some(url)) = (main, url) {
                // A new page: forget the last page's icon URLs.
                self.favicon.lock().unwrap_or_else(PoisonError::into_inner).clear();
                (self.events)(PageEvent::Address(url.to_string()));
            }
        }
    }
}
