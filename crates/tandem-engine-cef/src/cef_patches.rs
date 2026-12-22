//! Which of tandem's CEF patches the running framework has.
//!
//! `build-cef-codecs.sh` stamps each patch's checksum and name into the framework. A
//! feature that needs a patch checks here first, since CEF's own download has none.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

/// Whether the framework's stamp, `Resources/tandem-patches.txt`, lists the patch whose
/// file name ends in `patch`. The number is left out, so a renumbered patch still counts.
#[must_use]
pub(crate) fn has(patch: &str) -> bool {
    let Some(stamp) = stamp_path() else {
        return false;
    };
    std::fs::read_to_string(&stamp).is_ok_and(|text| lists(&text, patch))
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

/// Whether a patch stamp names `patch`. Each line is a checksum and a file name.
fn lists(stamp: &str, patch: &str) -> bool {
    stamp.lines().any(|line| line.trim_end().ends_with(patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_stamp_naming_the_patch_counts() {
        let patch = "-fedcm-through-the-embedder.patch";
        let with = "aa  ./0015-code-cache-without-heat-check.patch\n\
                    bb  ./0016-fedcm-through-the-embedder.patch\n";
        assert!(lists(with, patch));
        assert!(!lists(
            "aa  ./0012-passwords-through-the-embedder.patch\n",
            patch
        ));
        assert!(!lists("", patch));
    }
}
