//! Whose install this is: a person trying tandem, the maker, or automation.
//!
//! Every event carries it as `install_kind`, so counts of people leave out the
//! maker's own Macs and test runners without knowing who anyone is. It is worked
//! out on the Mac from three plain facts, and only the one word leaves it.
//!
//! - `automation`: `CI` or `GITHUB_ACTIONS` is set, a script chose the profile
//!   with `TANDEM_PROFILE`, or the Mac is virtual (`kern.hv_vmm_present`), as
//!   every hosted CI runner is.
//! - `maker`: the file [`MAKER_FILE`] exists under the home folder.
//!   `just telemetry-maker` makes it, once on each of the maker's Macs.
//! - `person`: anything else.

use std::path::Path;
use std::process::Command;

/// The marker of a maker's Mac, under the home folder.
pub(crate) const MAKER_FILE: &str = "Library/Application Support/tandem/maker";

/// Variables that say a script or a CI runner launched tandem.
const AUTOMATION_VARS: [&str; 3] = ["CI", "GITHUB_ACTIONS", "TANDEM_PROFILE"];

/// Whose install this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstallKind {
    /// Someone trying tandem.
    Person,
    /// One of the maker's own Macs.
    Maker,
    /// A test run, a CI runner or a virtual Mac.
    Automation,
}

impl InstallKind {
    /// The name events carry.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Maker => "maker",
            Self::Automation => "automation",
        }
    }

    /// This Mac's kind. Runs `sysctl` once, so call it off the main thread.
    pub(crate) fn detect() -> Self {
        let maker =
            std::env::var_os("HOME").is_some_and(|home| Path::new(&home).join(MAKER_FILE).exists());
        Self::from_signals(|k| std::env::var(k).ok(), maker, virtual_mac)
    }

    /// The kind from the environment (`get` reads one variable), the maker
    /// marker, and whether the Mac is virtual, asked only when it matters.
    fn from_signals(
        get: impl Fn(&str) -> Option<String>,
        maker: bool,
        virtual_mac: impl FnOnce() -> bool,
    ) -> Self {
        let set = |k: &str| {
            get(k).is_some_and(|v| {
                let v = v.trim().to_ascii_lowercase();
                !v.is_empty() && v != "0" && v != "false"
            })
        };
        if AUTOMATION_VARS.iter().any(|k| set(k)) || virtual_mac() {
            Self::Automation
        } else if maker {
            Self::Maker
        } else {
            Self::Person
        }
    }
}

/// True on a virtual Mac. False when `sysctl` cannot say.
fn virtual_mac() -> bool {
    Command::new("/usr/sbin/sysctl")
        .args(["-n", "kern.hv_vmm_present"])
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"1")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |k| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
    }

    fn kind(pairs: &[(&str, &str)], maker: bool, virtual_mac: bool) -> &'static str {
        InstallKind::from_signals(env(pairs), maker, || virtual_mac).name()
    }

    #[test]
    fn a_plain_mac_is_a_person() {
        assert_eq!(kind(&[], false, false), "person");
        assert_eq!(kind(&[("CI", "false"), ("CI", "")], false, false), "person");
    }

    #[test]
    fn the_marker_says_maker() {
        assert_eq!(kind(&[], true, false), "maker");
    }

    #[test]
    fn ci_scripts_and_virtual_macs_are_automation() {
        assert_eq!(kind(&[("CI", "true")], false, false), "automation");
        assert_eq!(
            kind(&[("GITHUB_ACTIONS", "true")], false, false),
            "automation"
        );
        assert_eq!(
            kind(&[("TANDEM_PROFILE", "/tmp/p")], false, false),
            "automation"
        );
        assert_eq!(kind(&[], false, true), "automation");
        // A maker's test run is still automation, so their real use stays apart.
        assert_eq!(
            kind(&[("TANDEM_PROFILE", "/tmp/p")], true, false),
            "automation"
        );
    }

    #[test]
    fn sysctl_answers_on_this_mac() {
        // Runs the real check: it must not fail, whatever the answer.
        let _ = virtual_mac();
    }
}
