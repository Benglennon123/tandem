//! Whether blocking is on for a site: its override, else the global switch.
//!
//! A site's override is a [`SitePermission::Ads`](tandem_core::SitePermission::Ads)
//! decision. `Allow` means the site shows ads, so blocking is off there. `Deny` means
//! blocking is on there whatever the global switch says.

use tandem_core::Decision;

/// True when pages of a site block ads and trackers.
#[must_use]
pub fn blocking_on(global: bool, site: Option<Decision>) -> bool {
    match site {
        Some(Decision::Allow) => false,
        Some(Decision::Deny) => true,
        None => global,
    }
}

/// The override that makes blocking `on` for a site while the global switch is
/// `global`. `None` means the site needs none, so any saved one is forgotten and the
/// site follows the global switch again.
#[must_use]
pub fn override_for(global: bool, on: bool) -> Option<Decision> {
    match (global, on) {
        (true, true) | (false, false) => None,
        (true, false) => Some(Decision::Allow),
        (false, true) => Some(Decision::Deny),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_no_override_the_global_switch_decides() {
        assert!(blocking_on(true, None));
        assert!(!blocking_on(false, None));
    }

    #[test]
    fn an_override_wins_over_the_global_switch() {
        assert!(!blocking_on(true, Some(Decision::Allow)));
        assert!(blocking_on(false, Some(Decision::Deny)));
    }

    #[test]
    fn the_saved_override_gives_the_asked_state() {
        for global in [true, false] {
            for on in [true, false] {
                assert_eq!(blocking_on(global, override_for(global, on)), on);
            }
        }
    }

    #[test]
    fn matching_the_global_switch_needs_no_override() {
        assert_eq!(override_for(true, true), None);
        assert_eq!(override_for(false, false), None);
    }
}
