//! Reads and asks for each [`Access`] through its framework. macOS only.
//!
//! Call on the main thread. Every answer comes back on the main thread, a turn of
//! the run loop later, even when it was known at once.
//!
//! - `reply`: carries an answer from any queue back to the main thread.
//! - `media`: the camera and the microphone, through AVFoundation.
//! - `bluetooth`: through Core Bluetooth.
//! - `location`: through Core Location.
//! - `notify`: through the User Notifications framework.

mod bluetooth;
mod location;
mod media;
mod notify;
mod reply;

use std::cell::Cell;

use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use tandem_passkeys::access::PasskeyAccess;

use crate::{Access, State};
use reply::Reply;

thread_local! {
    /// True once screen recording was asked for in this run. macOS cannot tell an
    /// unasked app from one that was told no.
    static SCREEN_ASKED: Cell<bool> = const { Cell::new(false) };
    /// Asks macOS has not answered yet.
    static ASKING: Cell<u32> = const { Cell::new(0) };
}

/// Reads where `access` stands, then calls `done` with it on the main thread.
pub fn check(access: Access, done: impl FnOnce(State) + 'static) {
    let reply = Reply::hold(done);
    match access {
        Access::Notifications => notify::check(reply),
        Access::Passkeys => reply.send(passkeys(tandem_passkeys::access::access())),
        Access::Bluetooth => reply.send(bluetooth::state()),
        Access::Camera => reply.send(media::state(media::Kind::Video)),
        Access::Microphone => reply.send(media::state(media::Kind::Audio)),
        Access::Location => reply.send(location::state()),
        Access::ScreenRecording => reply.send(screen()),
    }
}

/// Where the camera, the microphone or location stands, without waiting. `None` when
/// macOS has not said yet, as for location just after launch, and for the others.
#[must_use]
pub fn now(access: Access) -> Option<State> {
    match access {
        Access::Camera => Some(media::state(media::Kind::Video)),
        Access::Microphone => Some(media::state(media::Kind::Audio)),
        Access::Location => location::known(),
        _ => None,
    }
}

/// True while macOS still has a question open that [`ask`] put to it.
#[must_use]
pub fn asking() -> bool {
    ASKING.with(Cell::get) > 0
}

/// Asks macOS for `access`, showing its prompt if it has not asked before, then
/// calls `done` with the answer on the main thread.
pub fn ask(access: Access, done: impl FnOnce(State) + 'static) {
    ASKING.with(|a| a.set(a.get() + 1));
    let reply = Reply::hold(move |state| {
        ASKING.with(|a| a.set(a.get().saturating_sub(1)));
        done(state);
    });
    tracing::info!(?access, "asking macOS for access");
    match access {
        Access::Notifications => notify::ask(reply),
        Access::Passkeys => {
            tandem_passkeys::access::request_access(move |a| reply.send(passkeys(a)));
        }
        Access::Bluetooth => bluetooth::ask(reply),
        Access::Camera => media::ask(media::Kind::Video, reply),
        Access::Microphone => media::ask(media::Kind::Audio, reply),
        Access::Location => location::ask(reply),
        Access::ScreenRecording => {
            SCREEN_ASKED.with(|a| a.set(true));
            // Shows the prompt at most once. It sends the human to System Settings,
            // and the answer takes hold the next time tandem starts.
            let allowed = CGRequestScreenCaptureAccess();
            reply.send(if allowed {
                State::Allowed
            } else {
                State::Denied
            });
        }
    }
}

fn passkeys(access: PasskeyAccess) -> State {
    match access {
        PasskeyAccess::NotEntitled => State::Unavailable,
        PasskeyAccess::NotAsked => State::NotAsked,
        PasskeyAccess::Allowed => State::Allowed,
        PasskeyAccess::Denied => State::Denied,
    }
}

fn screen() -> State {
    if CGPreflightScreenCaptureAccess() {
        State::Allowed
    } else if SCREEN_ASKED.with(Cell::get) {
        State::Denied
    } else {
        State::NotAsked
    }
}
