//! The CEF client: the one place that wires each handler to an embedded page.

use super::*;

wrap_client! {
    pub(super) struct EmbedClient {
        events: PageEvents,
        favicon: FaviconRequest,
        audible: PageAudio,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(EmbedDisplayHandler::new(
                self.events.clone(),
                self.favicon.clone(),
                self.audible.clone(),
            ))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(EmbedLifeSpanHandler::new(self.events.clone()))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(download::EmbedDownloadHandler::new(self.events.clone()))
        }

        fn find_handler(&self) -> Option<FindHandler> {
            Some(find::handler(self.events.clone()))
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(crate::context_menu::handler(self.events.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(EmbedLoadHandler::new(
                self.events.clone(),
                self.favicon.clone(),
            ))
        }
    }
}
