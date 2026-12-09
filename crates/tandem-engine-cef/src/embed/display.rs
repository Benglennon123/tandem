//! Display handler: titles, addresses, favicon changes, fullscreen, media watcher messages,
//! calls and the link under the pointer.

use super::*;
use crate::agent::journal::{Console, Level};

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
            let browser = browser.map_or(0, |b| b.identifier());
            // 1 keeps the watcher's own messages out of the page's console.
            let ours = audio_message(&self.audible, &self.events, &message)
                || drm_message(&self.events, &message)
                || document_pip::size_message(browser, &message)
                || pip_message(&self.events, &message);
            if !ours {
                let source = source.map(CefString::to_string).unwrap_or_default();
                if level == LogSeverity::ERROR {
                    // Off unless asked for: the site compatibility suite reads these.
                    tracing::debug!(target: "tandem::console", browser, ?source, line, text = ?message, "console error");
                }
                // Kept only for a page an agent drives. See `agent::journal`.
                let level = console_level(level);
                let line = u32::try_from(line).unwrap_or(0);
                super::devtools::console(browser, Console::new(level, message, source, line));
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
            tracing::debug!(?urls, "favicon urls reported");
            let page = browser
                .main_frame()
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_default();
            self.favicon
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .set(&page, urls.clone());
            fetch_favicon(browser, urls, 0, self.favicon.clone(), self.events.clone());
        }

        fn on_media_access_change(
            &self,
            _browser: Option<&mut Browser>,
            has_video_access: i32,
            has_audio_access: i32,
        ) {
            // Camera, microphone or screen in use: a call, which floats whole.
            let call = has_video_access != 0 || has_audio_access != 0;
            (self.events)(PageEvent::PictureInPicture(crate::pip::PipReport::Call(call)));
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
                // A new address on another site: forget the last page's icon URLs.
                // A same-page URL change, as a single-page app makes, keeps them,
                // so an icon still downloading lands. So does sound, as Spotify
                // plays on while you browse. Load start forgets both for a new
                // document.
                let url = url.to_string();
                self.favicon
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .address_changed(&url);
                (self.events)(PageEvent::Address(url));
            }
        }
    }
}

/// A console message's level, from CEF's severity.
fn console_level(level: LogSeverity) -> Level {
    if level == LogSeverity::ERROR || level == LogSeverity::FATAL {
        Level::Error
    } else if level == LogSeverity::WARNING {
        Level::Warning
    } else if level == LogSeverity::INFO || level == LogSeverity::DEFAULT {
        Level::Info
    } else {
        Level::Debug
    }
}
