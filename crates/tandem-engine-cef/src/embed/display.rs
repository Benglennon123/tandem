//! Display handler: titles, addresses, favicon changes, fullscreen, media watcher messages
//! and the link under the pointer.

use super::*;

wrap_display_handler! {
    pub(super) struct EmbedDisplayHandler {
        events: PageEvents,
        favicon: FaviconRequest,
        audible: PageAudio,
    }

    impl DisplayHandler {
        fn on_fullscreen_mode_change(&self, _browser: Option<&mut Browser>, fullscreen: i32) {
            (self.events)(PageEvent::Fullscreen(fullscreen != 0));
        }

        fn on_console_message(
            &self,
            browser: Option<&mut Browser>,
            level: LogSeverity,
            message: Option<&CefString>,
            source: Option<&CefString>,
            line: i32,
        ) -> i32 {
            let message = message.map(CefString::to_string).unwrap_or_default();
            // 1 keeps the watcher's own messages out of the page's console.
            let ours = audio_message(&self.audible, &self.events, &message)
                || drm_message(&self.events, &message)
                || pip_message(&self.events, &message);
            if !ours && level == LogSeverity::ERROR {
                // Off unless asked for: the site compatibility suite reads these.
                let source = source.map(CefString::to_string).unwrap_or_default();
                let browser = browser.map_or(0, |b| b.identifier());
                tracing::debug!(target: "tandem::console", browser, ?source, line, text = ?message, "console error");
            }
            i32::from(ours)
        }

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

        fn on_status_message(&self, _browser: Option<&mut Browser>, value: Option<&CefString>) {
            let url = value.map(CefString::to_string).unwrap_or_default();
            (self.events)(PageEvent::LinkHover(url));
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
                // A new address: forget the last page's icon URLs. Sound is kept,
                // since a same-page URL change, as Spotify makes while you browse,
                // leaves it playing. Load start forgets it for a new document.
                self.favicon.lock().unwrap_or_else(PoisonError::into_inner).clear();
                (self.events)(PageEvent::Address(url.to_string()));
            }
        }
    }
}
