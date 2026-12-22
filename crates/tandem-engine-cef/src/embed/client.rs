//! The CEF client: the one place that wires each handler to an embedded page.

use super::*;

wrap_client! {
    pub(super) struct EmbedClient {
        events: PageEvents,
        favicon: FaviconRequest,
        audible: PageAudio,
        slot: Slot<LiveBrowser>,
        owner: OwnerSlot,
        private: bool,
        start_page: StartPageSlot,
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
            Some(EmbedLifeSpanHandler::new(
                self.events.clone(),
                self.slot.clone(),
                self.owner.clone(),
                self.private,
            ))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(download::EmbedDownloadHandler::new(
                self.events.clone(),
                self.owner.clone(),
            ))
        }

        fn find_handler(&self) -> Option<FindHandler> {
            Some(find::handler(self.events.clone()))
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(crate::context_menu::handler(
                self.events.clone(),
                self.owner.clone(),
            ))
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(keyboard::EmbedKeyboardHandler::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(EmbedRequestHandler::new(
                self.events.clone(),
                self.private,
                self.start_page.clone(),
            ))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(EmbedLoadHandler::new(
                self.events.clone(),
                self.favicon.clone(),
                self.audible.clone(),
                self.private,
            ))
        }
        // An agent's tab keeps its dialogs for the agent. The human's tabs show them.
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(jsdialog::handler(self.owner.clone()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(crate::prompts::permission_handler(self.owner.clone()))
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let (frame, message) = (frame.as_deref(), message.as_deref());
            let handled = hang::on_process_message(browser.as_deref(), message)
                || crate::prompts::on_process_message(frame, message)
                || crate::passkeys::on_process_message(browser.as_deref(), frame, message)
                || crate::password_memory::browser::on_process_message(frame, message)
                || crate::sign_in_guard::browser::on_process_message(
                    browser.as_deref(),
                    &self.owner,
                    message,
                )
                || process_sites::on_process_message(browser.as_deref(), frame, message)
                || place::on_process_message(frame, message, &self.events)
                || edge::on_process_message(frame, message, &self.events)
                || crate::link_ahead::browser::on_process_message(frame, message, |url| {
                    request::leaves_start_page(&self.start_page, url)
                })
                || frame_check::on_process_message(browser.as_deref(), frame, message)
                || crate::page_timing::on_process_message(message).is_some_and(|note| {
                    match note {
                        crate::page_timing::Note::Painted => (self.events)(PageEvent::Painted),
                        crate::page_timing::Note::Load(load) => {
                            (self.events)(PageEvent::LoadTimed(load));
                        }
                        crate::page_timing::Note::View => {}
                    }
                    true
                })
                || crate::nearby_sign_in::on_process_message(browser.as_deref(), frame, message)
                    .is_some_and(|nearby| {
                        if let Some((frame_url, top_url)) = nearby {
                            (self.events)(PageEvent::NearbySignIn { frame_url, top_url });
                        }
                        true
                    });
            i32::from(handled)
        }
    }
}
