//! What a WebKit page calls itself.
//!
//! The engine is Safari's, and Spotify serves its player only to a user agent that
//! says so: without `Version/` and `Safari/` it shows a page for phones. So the page
//! says both, and then says tandem.

/// The end of the user agent, after WebKit's own part.
#[must_use]
pub fn suffix(safari: &str, tandem: &str) -> String {
    format!("Version/{safari} Safari/605.1.15 tandem/{tandem}")
}

/// Safari's version when it cannot be read: since macOS 26 it is macOS's own.
#[must_use]
pub fn safari_for_macos(major: isize) -> String {
    match major {
        ..=14 => "17.6".to_owned(),
        15 => "18.6".to_owned(),
        newer => format!("{newer}.0"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_safari_and_tandem() {
        assert_eq!(
            suffix("27.2", "0.2.7"),
            "Version/27.2 Safari/605.1.15 tandem/0.2.7"
        );
    }

    #[test]
    fn safari_follows_macos() {
        assert_eq!(safari_for_macos(14), "17.6");
        assert_eq!(safari_for_macos(27), "27.0");
    }
}
