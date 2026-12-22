//! Life span handler: popups, creation and closing.
//!
//! `on_after_created` hands a new browser to its page's [`Slot`]. New pages an
//! agent's page asks for go to [`agent_popup`]. The human's go to [`crate::popup`].

use super::*;

wrap_life_span_handler! {
    pub(super) struct EmbedLifeSpanHandler {
        events: PageEvents,
        slot: Slot<LiveBrowser>,
        owner: OwnerSlot,
        private: bool,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: i32,
            popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // A page loading ahead opens nothing.
            let id = browser.map(|b| b.identifier());
            if id.is_some_and(|id| crate::ahead::refuse(id, Holdback::Popup)) {
                return 1;
            }
            // Popups are tailored like any page.
            let agent = crate::prompts::owner_of(&self.owner);
            if target_disposition == WindowOpenDisposition::NEW_PICTURE_IN_PICTURE {
                // Picture in picture is the human's. An agent's page never floats.
                let Some(id) = id.filter(|_| agent.is_none()) else {
                    return 1;
                };
                return document_pip::on_before_popup(
                    id,
                    &self.events,
                    self.private,
                    user_gesture,
                    window_info,
                    client,
                );
            }
            if let Some(extra) = extra_info {
                crate::tailors::add_extra_info(extra);
                // A human's popup shows in a tab and is watched for media like one.
                // An agent's has no display handler to read the watcher.
                if agent.is_none() {
                    crate::media::add_extra_info(extra);
                }
            }
            // An agent's new pages, links and popups alike, become the agent's tabs.
            if let Some(owner) = agent {
                return agent_popup::on_before_popup(
                    &owner,
                    &self.events,
                    target_url,
                    window_info,
                    client,
                );
            }
            // Scripted popups get a window and keep their opener. Links open as tabs.
            let opener = crate::popup::Opener {
                events: &self.events,
                private: self.private,
            };
            crate::popup::on_before_popup(
                opener,
                target_url,
                target_disposition,
                user_gesture,
                popup_features,
                window_info,
                client,
            )
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            browsers::register_browser(browser.clone());
            // Counted until `on_before_close`, even if it closes on arrival.
            crate::live::opened(crate::live::Kind::Embedded);
            let live = LiveBrowser::new(browser.clone());
            if QUITTING.load(Ordering::SeqCst) {
                // The app began quitting while this browser was being made, so the
                // close sent to every browser missed it.
                self.slot.fail();
                live.close();
                return;
            }
            match self.slot.arrived(&live) {
                Arrival::Kept => {
                    live.fill_parent();
                    hang::track(browser, self.events.clone());
                    // The human's tabs fill and save passwords. A tab an agent opened
                    // names its agent already, and stays off until it is the human's.
                    // See `passwords`.
                    let owned = self.owner.lock().map(|o| o.is_some()).unwrap_or(true);
                    crate::passwords::arrived(&live, self.events.clone(), owned);
                    // So does FedCM sign-in, with the same rule. See `fedcm`.
                    crate::fedcm::arrived(&live, self.events.clone(), self.private, owned);
                    // And Chromium's passkeys. See `passkey_gate`.
                    crate::passkey_gate::arrived(&live, owned);
                    tracing::info!(browser = live.id(), "embedded browser created");
                }
                Arrival::Close => {
                    tracing::info!(browser = live.id(), "embedded browser closed on arrival");
                    live.close();
                }
                Arrival::Ignored => {}
            }
        }

        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            // Returning 0 makes CEF close the browser's top level window, which is the
            // whole chrome. Only allow that when the app is quitting anyway. Otherwise
            // the chrome has already dropped the tab's view.
            i32::from(!QUITTING.load(Ordering::SeqCst))
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                tracing::info!(browser = browser.identifier(), "embedded browser closed");
                hang::untrack(browser.identifier());
                document_pip::forget(browser.identifier());
                crate::docked_devtools::page_closed(browser.identifier());
                crate::ahead::release(browser.identifier());
                load::forget(browser.identifier());
                crate::link_ahead::browser::forget(browser.identifier());
                process_sites::forget(browser.identifier());
                quiet_neighbours::closed(browser.identifier());
                place::forget(browser.identifier());
                frame_check::forget(browser.identifier());
                no_store::forget(browser.identifier());
                devtools::forget(browser.identifier());
                crate::passwords::forget(browser.identifier());
                crate::fedcm::forget(browser.identifier());
                crate::passkey_gate::forget(browser.identifier());
                crate::sign_in_guard::browser::forget(browser.identifier());
                crate::live::closed(crate::live::Kind::Embedded);
                browsers::unregister_browser(browser.identifier(), QUITTING.load(Ordering::SeqCst));
                // An agent's tab the human closed leaves the broker too.
                if let Some(owner) = crate::prompts::owner_of(&self.owner) {
                    (owner.report)(tandem_engine::PageReport::Closed);
                }
            }
        }
    }
}
