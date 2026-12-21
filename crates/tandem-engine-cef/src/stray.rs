//! Browsers Chrome makes on its own, outside tandem's windows.
//!
//! A DevTools client can open a tab with `/json/new` or `Target.createTarget`, and
//! Chrome shows it in a Chrome-style window of its own. CEF gives such a browser
//! the app's default client. With none it is unmanaged: tandem never hears of it,
//! and CEF holds the message loop open until someone closes its window by hand. So
//! a background run driven over DevTools never quit on SIGTERM.
//!
//! [`StrayClient`] is that default client. It only tracks the browser in
//! [`crate::browsers`], so quitting closes it with every other.

use cef::*;

use crate::browsers;

wrap_client! {
    // The client for a browser Chrome made itself. It only tracks the browser.
    pub(crate) struct StrayClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(StrayLifeSpanHandler::new())
        }
    }
}

wrap_life_span_handler! {
    struct StrayLifeSpanHandler;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            tracing::info!(browser = browser.identifier(), "browser opened outside tandem");
            browsers::register_stray(browser.clone());
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                tracing::info!(browser = browser.identifier(), "browser outside tandem closed");
                browsers::unregister_stray(browser.identifier());
            }
        }
    }
}
