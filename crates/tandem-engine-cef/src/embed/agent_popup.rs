//! New pages an agent's page opens: `window.open` popups and `target=_blank` links.
//!
//! Each one becomes a real CEF popup browser, so it keeps `window.opener` and an OAuth
//! sign-in can report back. Its native window is created hidden, so it never takes
//! focus or covers the human's work, and the page is told it is visible, so its timers
//! run at full speed. The broker registers it as a tab of the same agent, through the
//! opener's [`PageReport::Opened`]. Dropping its page, or `window.close()`, closes it.

use tandem_engine::{NewPage, PageOwner, PageReport};
use url::Url;

use super::*;
use crate::agent::AgentPage;

/// The size a hidden agent popup lays its page out at, in points.
const POPUP_SIZE: (i32, i32) = (1280, 800);

/// Opens a new page asked for by an agent's page `owner` drives, as a popup of the
/// same agent. Returns what `on_before_popup` should return: 0 to let CEF make it.
pub(super) fn on_before_popup(
    owner: &PageOwner,
    events: &PageEvents,
    target_url: Option<&CefString>,
    window_info: Option<&mut WindowInfo>,
    client: Option<&mut Option<Client>>,
) -> i32 {
    let (Some(window_info), Some(client)) = (window_info, client) else {
        return 1;
    };
    let url = target_url.map(CefString::to_string).unwrap_or_default();
    *window_info = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        hidden: 1,
        bounds: Rect {
            x: 0,
            y: 0,
            width: POPUP_SIZE.0,
            height: POPUP_SIZE.1,
        },
        ..Default::default()
    };
    let slot = Slot::default();
    let popup_owner = OwnerSlot::default();
    *client = Some(AgentPopupClient::new(
        downloads_only(events),
        slot.clone(),
        popup_owner.clone(),
    ));
    let browser = EmbeddedBrowser {
        slot,
        owner: popup_owner,
        // An agent's popup is never a start point.
        start_page: StartPageSlot::default(),
    };
    let page: NewPage = Box::new(move |owner| Box::new(AgentPage::popup(browser, owner)));
    tracing::info!("agent page opened a popup");
    (owner.report)(PageReport::Opened {
        url: Url::parse(&url).ok(),
        page,
    });
    0
}

/// The opener's events, keeping only downloads, so they still show in the chrome's
/// downloads. Titles and addresses belong to the opener's tab, not the popup.
fn downloads_only(events: &PageEvents) -> PageEvents {
    let events = events.clone();
    Arc::new(move |event| {
        if matches!(event, PageEvent::Download(_)) {
            events(event);
        }
    })
}

wrap_client! {
    struct AgentPopupClient {
        events: PageEvents,
        slot: Slot<LiveBrowser>,
        owner: OwnerSlot,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(AgentPopupLifeSpan::new(
                self.events.clone(),
                self.slot.clone(),
                self.owner.clone(),
            ))
        }

        // An agent's popups block ads as its tabs do. Agents never use private windows.
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(blocking::PopupRequests::new(false))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(blocking::PopupLoads::new(false))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(download::EmbedDownloadHandler::new(
                self.events.clone(),
                self.owner.clone(),
            ))
        }

        // An agent popup is the agent's page, so its right clicks get no native menu.
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(crate::context_menu::handler(
                self.events.clone(),
                self.owner.clone(),
            ))
        }

        // As the human's popups do. The page has no tab to draw a prompt over.
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(crate::prompts::dialog_handler(Arc::default()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(crate::prompts::permission_handler(Arc::default()))
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let (frame, message) = (frame.as_deref(), message.as_deref());
            let handled = crate::prompts::on_process_message(frame, message)
                || crate::password_memory::browser::on_process_message(frame, message)
                || crate::sign_in_guard::browser::on_process_message(
                    browser.as_deref(),
                    &self.owner,
                    message,
                );
            i32::from(handled)
        }
    }
}

wrap_life_span_handler! {
    struct AgentPopupLifeSpan {
        events: PageEvents,
        slot: Slot<LiveBrowser>,
        owner: OwnerSlot,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // Popups are tailored like any page.
            if let Some(extra) = extra_info {
                crate::tailors::add_extra_info(extra);
            }
            match crate::prompts::owner_of(&self.owner) {
                Some(owner) => {
                    on_before_popup(&owner, &self.events, target_url, window_info, client)
                }
                None => 1,
            }
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            browsers::register_browser(browser.clone());
            crate::live::opened(crate::live::Kind::Popup);
            let live = LiveBrowser::new(browser.clone());
            if QUITTING.load(Ordering::SeqCst) {
                self.slot.fail();
                live.close();
                return;
            }
            match self.slot.arrived(&live) {
                Arrival::Kept => {
                    // Hidden from the screen, but not from Chromium, so timers run.
                    if let Some(host) = browser.host() {
                        host.was_hidden(0);
                    }
                    tracing::info!(browser = live.id(), "agent popup created");
                }
                Arrival::Close => live.close(),
                Arrival::Ignored => {}
            }
        }

        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            // CEF owns the popup's hidden window. Let it close it.
            0
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let id = browser.identifier();
            tracing::info!(browser = id, "agent popup closed");
            // Nothing left to close when the broker drops the page.
            self.slot.fail();
            devtools::forget(id);
            crate::sign_in_guard::browser::forget(id);
            crate::live::closed(crate::live::Kind::Popup);
            browsers::unregister_browser(id, QUITTING.load(Ordering::SeqCst));
            if let Some(owner) = crate::prompts::owner_of(&self.owner) {
                (owner.report)(PageReport::Closed);
            }
        }
    }
}
