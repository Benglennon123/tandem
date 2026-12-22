//! Asks macOS for Bluetooth when a human tab signs in with a phone or a security
//! key nearby.
//!
//! The engine raises [`PageEvent::NearbySignIn`] when a page starts a WebAuthn
//! request that may reach one. Chromium does not ask macOS for Bluetooth, so until
//! the human allows it the page waits on "Connecting". Here we read where Bluetooth
//! stands: not asked yet, we ask, and macOS shows its prompt. Off in System
//! Settings, [`access_off`] says so in a card over the page.
//!
//! Only the focused page in front of the key window, driven by the human, asks. A
//! background tab, a page loading ahead or a tab an agent drives never does. Everything runs on the main thread.
//!
//! [`PageEvent::NearbySignIn`]: tandem_engine_cef::embed::PageEvent::NearbySignIn

use tandem_access::Access;
use tandem_core::TabId;
use tandem_ui_mac::model::nearby_sign_in::{self, Step};
use tandem_ui_mac::model::sign_in_gate::Refusal;

use crate::access_off;

/// The tab's page started a sign-in that may reach a phone or a security key.
/// `refused` says why it may not ask, when the gate refused it. See `chrome::sign_in`.
pub(crate) fn started(tab: TabId, refused: Option<Refusal>) {
    if let Some(refusal) = refused {
        tracing::info!(%tab, why = refusal.name(), "nearby sign-in. not asking");
        return;
    }
    tandem_access::check(Access::Bluetooth, move |state| {
        let step = nearby_sign_in::step(state);
        tracing::info!(%tab, ?state, ?step, "nearby sign-in");
        match step {
            Step::Ask => tandem_access::ask(Access::Bluetooth, move |state| {
                tracing::info!(%tab, ?state, "bluetooth answered for a sign-in");
            }),
            Step::Tell => access_off::tell(tab, &[Access::Bluetooth]),
            Step::Nothing => {}
        }
    });
}
