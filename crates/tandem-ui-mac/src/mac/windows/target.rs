//! The menu bar's target: sends each chrome command to the right window.
//!
//! Window commands open windows. A command made while a quick window is key goes
//! to that quick window, or to the main window it belongs to. Every other command
//! goes to the window the human used last.

use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSObject;

use super::{Shared, most_recent, open_window};
use crate::mac::{BrowserChrome, QuickRoute};
use crate::model::{Command, WindowKind};

/// Every open window, for a look that may call back into the coordinator.
fn all_chromes(shared: &Shared) -> Vec<Rc<BrowserChrome>> {
    shared.inner.borrow().chromes.values().cloned().collect()
}

/// True when a quick window is key. See `controller::quick`.
fn quick_is_key(shared: &Shared) -> bool {
    all_chromes(shared).iter().any(|c| c.quick_is_key())
}

/// Runs `command` for the quick window that is key, if there is one. A command
/// for the main window, such as a new tab, brings that window forward and runs
/// there. Returns false when no quick window is key.
fn run_in_quick_window(shared: &Shared, command: Command) -> bool {
    for chrome in all_chromes(shared) {
        match chrome.quick_command(command) {
            QuickRoute::NotQuick => {}
            QuickRoute::Done => return true,
            QuickRoute::Main => {
                chrome.show();
                chrome.perform(command);
                return true;
            }
        }
    }
    false
}

/// Instance variables of [`WindowTarget`].
pub(super) struct WindowTargetIvars {
    shared: Weak<Shared>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The action matches a menu item's
    // signature, and the ivar is only touched on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemWindowTarget"]
    #[ivars = WindowTargetIvars]
    pub(super) struct WindowTarget;

    impl WindowTarget {
        #[unsafe(method(performChromeCommand:))]
        fn perform_command(&self, sender: Option<&NSMenuItem>) {
            let Some(command) = sender.and_then(|s| Command::from_tag(s.tag())) else {
                return;
            };
            let Some(shared) = self.ivars().shared.upgrade() else {
                return;
            };
            let via = crate::mac::usage::via_menu(self.mtm());
            match command {
                Command::NewWindow | Command::NewPrivateWindow => {
                    // These never reach a window's controller, so they are
                    // counted here.
                    tandem_telemetry::record(tandem_telemetry::Event::CommandUsed {
                        command: command.name(),
                        via,
                    });
                    let kind = if command == Command::NewWindow {
                        WindowKind::Normal
                    } else {
                        WindowKind::Private
                    };
                    open_window(&shared, kind, None, true);
                }
                other => {
                    // A floating call takes typing, so ⌘W can be meant for it.
                    if other == Command::CloseTab
                        && all_chromes(&shared).iter().any(|c| c.close_key_pip())
                    {
                        return;
                    }
                    if run_in_quick_window(&shared, other) {
                        return;
                    }
                    if let Some(chrome) = most_recent(&shared) {
                        chrome.perform_via(other, via);
                    }
                }
            }
        }
    }

    impl WindowTarget {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let shared = self.ivars().shared.upgrade();
            let command = Command::from_tag(item.tag());
            if shared.as_deref().is_some_and(quick_is_key) {
                // A quick window has no find bar. Everything else it runs, or
                // hands to its main window.
                !matches!(
                    command,
                    Some(
                        Command::Find
                            | Command::FindNext
                            | Command::FindPrevious
                            | Command::CloseFind
                    )
                )
            } else {
                match shared.and_then(|s| most_recent(&s)) {
                    // SAFETY: the controller implements validateMenuItem:, taking a
                    // menu item and returning BOOL.
                    Some(chrome) => unsafe {
                        msg_send![&*chrome.controller, validateMenuItem: item]
                    },
                    None => matches!(
                        command,
                        Some(Command::NewWindow | Command::NewPrivateWindow)
                    ),
                }
            }
        }
    }

    unsafe impl NSObjectProtocol for WindowTarget {}
);

impl WindowTarget {
    pub(super) fn new(mtm: MainThreadMarker, shared: Weak<Shared>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(WindowTargetIvars { shared });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}
