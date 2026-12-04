//! The open source licenses tandem ships with: where the bundle keeps them, and the
//! page Settings, Updates opens. `scripts/release/licenses.sh` writes the folder.
//! See docs/licenses.md.

use std::path::{Path, PathBuf};

use url::Url;

/// The button in Settings, Updates.
pub const BUTTON: &str = "Open source licenses";

/// The line above the button.
pub const HINT: &str = "tandem is built on Chromium and other open source software.";

/// The folder under the bundle's `Contents/Resources` that holds them.
const FOLDER: &str = "licenses";

/// The page that links every license file.
const INDEX: &str = "index.html";

/// The index page, inside the bundle's resources folder.
#[must_use]
pub fn index_path(resources: &Path) -> PathBuf {
    resources.join(FOLDER).join(INDEX)
}

/// The URL that opens the index in a tab, or `None` when this build carries no
/// licenses, such as a run outside an app bundle. `exists` checks a path.
#[must_use]
pub fn index_url(resources: &Path, exists: impl Fn(&Path) -> bool) -> Option<String> {
    let path = index_path(resources);
    if !exists(&path) {
        return None;
    }
    Url::from_file_path(&path).ok().map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_sits_in_the_licenses_folder() {
        let resources = Path::new("/Applications/tandem.app/Contents/Resources");
        assert_eq!(
            index_path(resources),
            Path::new("/Applications/tandem.app/Contents/Resources/licenses/index.html")
        );
    }

    #[test]
    fn url_is_a_file_url_with_spaces_escaped() {
        let resources = Path::new("/Users/me/My Apps/tandem.app/Contents/Resources");
        assert_eq!(
            index_url(resources, |_| true).as_deref(),
            Some("file:///Users/me/My%20Apps/tandem.app/Contents/Resources/licenses/index.html")
        );
    }

    #[test]
    fn no_url_without_the_files() {
        assert_eq!(index_url(Path::new("/tmp/nowhere"), |_| false), None);
    }

    #[test]
    fn copy_is_calm() {
        for line in [BUTTON, HINT] {
            assert!(!line.contains('!'));
            assert!(
                line.chars()
                    .next()
                    .is_some_and(|c| c.is_uppercase() || c == 't')
            );
        }
    }
}
