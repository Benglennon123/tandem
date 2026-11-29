//! Keyboard handler: Esc leaves HTML fullscreen, as it does in other browsers.

use cef::*;

use crate::fullscreen_key::{KeyPress, leaves_fullscreen};

wrap_keyboard_handler! {
    pub(super) struct EmbedKeyboardHandler;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: *mut u8,
            _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(event)) = (browser, event) else {
                return 0;
            };
            let Some(host) = browser.host() else { return 0 };
            let key = KeyPress {
                key_down: event.type_ == KeyEventType::RAWKEYDOWN,
                code: event.windows_key_code,
                modifiers: event.modifiers,
            };
            if !leaves_fullscreen(key, host.is_fullscreen() != 0) {
                return 0;
            }
            // The page reports fullscreen off through the display handler.
            host.exit_fullscreen(1);
            tracing::debug!("esc left fullscreen");
            1
        }
    }
}
