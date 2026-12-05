//! The notice a tab shows when its site's protected media will not play.
//!
//! Sites such as Spotify and Netflix lock their media with Widevine, and their
//! license servers unlock it only for browsers Google has verified. tandem is not
//! verified yet, so they refuse it. The engine reports each refusal. Left alone, the
//! site shows its own vague error, or skips track after track.
//!
//! [`notice`] and [`explanation`] hold the copy. When to show it is
//! [`crate::model::site_notices::Notices`]. The card itself is the prompt card,
//! drawn by the app.

use crate::model::site_notices::NoticeCopy;

/// The first card: what happened, and where to play it for now.
#[must_use]
pub fn notice(site: &str) -> NoticeCopy {
    NoticeCopy {
        title: format!("{site} won't play here yet"),
        message: "We're working on it. For now, play it in the site's own app or in a \
                  browser like Safari."
            .to_owned(),
        accept: "More information",
        decline: Some("Dismiss"),
    }
}

/// The card "More information" opens: why it happens.
#[must_use]
pub fn explanation() -> NoticeCopy {
    NoticeCopy {
        title: "Why this happens".to_owned(),
        message: "Sites like Spotify and Netflix lock their music and video with Widevine. \
                  They unlock it only for browsers Google has verified, and tandem is not \
                  verified yet."
            .to_owned(),
        accept: "OK",
        decline: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPOTIFY: &str = "open.spotify.com";

    #[test]
    fn copy_is_calm_and_short() {
        for copy in [notice(SPOTIFY), explanation()] {
            let text = format!("{} {}", copy.title, copy.message);
            assert!(!text.contains('!'));
            assert!(!text.contains('\u{2014}'), "no em dashes");
            assert!(copy.title.len() <= 40, "{}", copy.title);
        }
        assert!(notice(SPOTIFY).title.starts_with(SPOTIFY));
        assert_eq!(notice(SPOTIFY).accept, "More information");
    }
}
