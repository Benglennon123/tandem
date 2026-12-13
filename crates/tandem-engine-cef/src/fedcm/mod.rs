//! FedCM sign-in, such as "Sign in with Google", through CEF patch 0016.
//!
//! Chrome draws FedCM's account chooser in its own browser window. An Alloy tab is in
//! none, and CEF 158 crashed when a page asked for one, so FedCM was off. Patch 0016
//! hands each FedCM dialog to tandem instead, as a `Tandem.fedcm*` event on the tab's
//! DevTools message observers. tandem shows it as a prompt over the tab, with one row
//! per account, and answers with `Tandem.answerFedCm`. The identity provider's
//! sign-in page opens in a popup window, like a script popup.
//!
//! FedCM works only in the human's tabs. [`arrived`] turns it on in a human tab, and
//! [`follow_owner`] turns it off while an agent drives the tab. In a tab that is off,
//! every FedCM request fails at once and the site falls back to its own sign-in, so an
//! agent never signs in through it.
//!
//! The whole feature is off unless `TANDEM_FEDCM` is set and the CEF framework lists
//! patch 0016, since turning FedCM on in a CEF without it brings the crash back.

mod copy;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod live;
mod wire;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use live::{arrived, follow_owner, forget};

use crate::switches::Switch;

/// The patch that hands FedCM's UI to tandem, as the framework's stamp names it.
const PATCH: &str = "-fedcm-through-the-embedder.patch";

/// The Chromium feature behind FedCM.
const FEATURE: &str = "FedCm";

/// Whether sites may use FedCM in this process: the flag is on and the CEF framework
/// has patch 0016. Read once, at startup.
#[must_use]
pub(crate) fn enabled() -> bool {
    tandem_core::flags::FEDCM.is_on() && framework_has_patch()
}

/// The switches that keep FedCM off unless `on`. CEF 158 without patch 0016 has no
/// FedCM dialog in Alloy style, and the browser process read a null pointer when a page
/// asked for one. claude.ai's sign-in page did, with Google signed in, and tandem
/// crashed on every launch that restored it. Without FedCM, Google's sign-in script
/// falls back to its own iframe and popup.
#[must_use]
pub(crate) fn switches(on: bool) -> Vec<Switch> {
    if on {
        return Vec::new();
    }
    vec![Switch {
        name: "disable-features".to_owned(),
        value: Some(FEATURE.to_owned()),
    }]
}

/// Whether the framework's patch stamp, `Resources/tandem-patches.txt`, lists patch
/// 0016. A framework without a stamp, such as CEF's own download, has none of tandem's
/// patches.
fn framework_has_patch() -> bool {
    let Some(stamp) = stamp_path() else {
        return false;
    };
    std::fs::read_to_string(&stamp).is_ok_and(|text| lists_patch(&text))
}

/// The framework's patch stamp, beside the running browser in its app bundle.
fn stamp_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(
        exe.parent()?.join(
            "../Frameworks/Chromium Embedded Framework.framework/Resources/tandem-patches.txt",
        ),
    )
}

/// Whether a patch stamp names patch 0016. Each line is a checksum and a file name.
fn lists_patch(stamp: &str) -> bool {
    stamp.lines().any(|line| line.trim_end().ends_with(PATCH))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::flags::{FEDCM, Unset};

    #[test]
    fn the_flag_leaves_fedcm_off_unless_set() {
        assert_eq!(FEDCM.unset, Unset::Off);
    }

    #[test]
    fn fedcm_is_turned_off_unless_on() {
        assert_eq!(
            switches(false),
            vec![Switch {
                name: "disable-features".into(),
                value: Some("FedCm".into()),
            }]
        );
        assert!(switches(true).is_empty());
    }

    #[test]
    fn turned_off_fedcm_survives_the_merge_with_the_other_features() {
        let merged = crate::switches::for_browser(Vec::new(), switches(false));
        let disabled = merged
            .iter()
            .find(|s| s.name == "disable-features")
            .and_then(|s| s.value.as_deref())
            .unwrap_or_default();
        assert!(disabled.split(',').any(|f| f == "FedCm"));
        let merged = crate::switches::for_browser(Vec::new(), switches(true));
        assert!(merged.iter().all(|s| {
            !s.value
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .any(|f| f == "FedCm")
        }));
    }

    #[test]
    fn only_a_stamp_naming_patch_0016_counts() {
        let with = "aa  ./0015-code-cache-without-heat-check.patch\n\
                    bb  ./0016-fedcm-through-the-embedder.patch\n";
        assert!(lists_patch(with));
        assert!(!lists_patch(
            "aa  ./0012-passwords-through-the-embedder.patch\n"
        ));
        assert!(!lists_patch(""));
    }
}
