//! Lets the macOS prompt stand in for tandem's own card, so the human is asked once.
//!
//! The first time a site needs the camera, the microphone or location, macOS asks
//! about tandem and would come right after our card about the site. A yes to macOS
//! then counts for the site that asked, and only that one. Every later site gets our
//! card, since macOS never asks again. Once macOS has a no on file, our card could
//! not help, so [`access_off`] says what is off instead.
//!
//! macOS does not name the site, so [`first`] allows this only when there is no doubt
//! which one asked: the focused page in front, driven by the human, in its own frame,
//! with no other macOS prompt open.

use std::time::Duration;

use tandem_access::{Access, State};
use tandem_core::SitePermission;
use tandem_engine_cef::embed::post_to_ui_after;
use tandem_engine_cef::prompts::First;

use crate::{access_off, chrome, passkeys};

/// How long after launch to read location, clear of the launch itself.
const WARM_AFTER: Duration = Duration::from_secs(5);

/// The macOS access behind a site permission, if macOS guards it.
pub(crate) fn access_of(permission: SitePermission) -> Option<Access> {
    match permission {
        SitePermission::Camera => Some(Access::Camera),
        SitePermission::Microphone => Some(Access::Microphone),
        SitePermission::Location => Some(Access::Location),
        _ => None,
    }
}

/// Reads location ahead of the first site that needs it. macOS takes a moment to
/// say where it stands.
pub(crate) fn warm() {
    post_to_ui_after(WARM_AFTER, || {
        let _ = tandem_access::now(Access::Location);
    });
}

/// Who answers when the page of `browser` asks for `asked`. Says what is off when
/// nobody can.
pub(crate) fn who(browser: i32, same_origin: bool, asked: &[SitePermission]) -> First {
    let Some(tab) = passkeys::tab_of(browser) else {
        return First::Card;
    };
    let clear =
        same_origin && !tandem_access::asking() && chrome::sign_in::check_chromium(tab).is_ok();
    let access: Option<Vec<Access>> = asked.iter().map(|p| access_of(*p)).collect();
    let access = access.unwrap_or_default();
    let states: Vec<_> = access
        .iter()
        .map(|a| (*a, tandem_access::now(*a)))
        .collect();
    let first = first(clear, &states);
    tracing::info!(%tab, clear, ?states, ?first, "who answers a site permission");
    if first == First::Refuse {
        access_off::tell(tab, &access);
    }
    first
}

/// Asks macOS for each of `left` in turn, then calls `done` with the ones it allowed.
pub(crate) fn ask(
    mut left: Vec<SitePermission>,
    mut allowed: Vec<SitePermission>,
    done: Box<dyn FnOnce(Vec<SitePermission>)>,
) {
    if left.is_empty() {
        done(allowed);
        return;
    }
    let next = left.remove(0);
    let Some(access) = access_of(next) else {
        ask(left, allowed, done);
        return;
    };
    tandem_access::ask(access, move |state| {
        tracing::info!(?access, ?state, "macOS answered for a site");
        if state == State::Allowed {
            allowed.push(next);
        }
        ask(left, allowed, done);
    });
}

/// Who answers, given where macOS stands on each thing asked for. `clear` is true
/// when there is no doubt which site the human would be answering.
fn first(clear: bool, states: &[(Access, Option<State>)]) -> First {
    let all = |state| !states.is_empty() && states.iter().all(|(_, s)| *s == Some(state));
    // Chromium shuts a site out of location for a week after a few refusals, even once
    // macOS allows it. So a no there still goes through the card.
    let location = states.iter().any(|(a, _)| *a == Access::Location);
    if clear && all(State::NotAsked) {
        First::System
    } else if clear && all(State::Denied) && !location {
        First::Refuse
    } else {
        First::Card
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALLOWED: Option<State> = Some(State::Allowed);
    const DENIED: Option<State> = Some(State::Denied);
    const NOT_ASKED: Option<State> = Some(State::NotAsked);

    #[test]
    fn macos_answers_only_the_first_time() {
        for access in [Access::Camera, Access::Microphone, Access::Location] {
            assert_eq!(first(true, &[(access, NOT_ASKED)]), First::System);
            assert_eq!(first(true, &[(access, ALLOWED)]), First::Card);
        }
    }

    #[test]
    fn any_doubt_about_the_site_shows_the_card() {
        assert_eq!(first(false, &[(Access::Camera, NOT_ASKED)]), First::Card);
        assert_eq!(first(false, &[(Access::Camera, DENIED)]), First::Card);
        assert_eq!(first(true, &[(Access::Location, None)]), First::Card);
        assert_eq!(first(true, &[]), First::Card);
    }

    #[test]
    fn macos_must_ask_about_all_of_it() {
        let call =
            |camera, mic| first(true, &[(Access::Camera, camera), (Access::Microphone, mic)]);
        assert_eq!(call(NOT_ASKED, NOT_ASKED), First::System);
        // macOS would ask about one, and the human would never see the other.
        assert_eq!(call(ALLOWED, NOT_ASKED), First::Card);
        assert_eq!(call(DENIED, NOT_ASKED), First::Card);
        assert_eq!(call(DENIED, DENIED), First::Refuse);
    }

    #[test]
    fn a_no_to_location_keeps_the_card() {
        assert_eq!(first(true, &[(Access::Location, DENIED)]), First::Card);
    }

    #[test]
    fn only_devices_and_location_are_macos_business() {
        assert_eq!(access_of(SitePermission::Camera), Some(Access::Camera));
        assert_eq!(access_of(SitePermission::Notifications), None);
        assert_eq!(access_of(SitePermission::Clipboard), None);
    }
}
