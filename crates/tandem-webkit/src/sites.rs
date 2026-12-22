//! The streaming sites that open in WebKit.

use url::Url;

/// Hosts whose players need protected media.
///
/// Only the hosts that play, never a service's sign-in host. Other sites sign people
/// in through `accounts.spotify.com`, and moving that page to another engine would
/// break their sign-in halfway.
const PLAYERS: [&str; 11] = [
    "open.spotify.com",
    "netflix.com",
    "www.netflix.com",
    "disneyplus.com",
    "www.disneyplus.com",
    "primevideo.com",
    "www.primevideo.com",
    "play.hbomax.com",
    "play.max.com",
    "music.apple.com",
    "tv.apple.com",
];

/// Hosts that sign people in to other sites.
const SIGN_IN: [&str; 7] = [
    "accounts.google.com",
    "appleid.apple.com",
    "idmsa.apple.com",
    "www.facebook.com",
    "m.facebook.com",
    "login.live.com",
    "login.microsoftonline.com",
];

/// True for a page that opens in WebKit.
#[must_use]
pub fn is_streaming(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| is_player(&url))
}

/// [`is_streaming`] for a parsed URL.
pub(crate) fn is_player(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.host_str().is_some_and(|host| PLAYERS.contains(&host))
}

/// True for a page of a service on the list, its sign-in and help pages included.
pub(crate) fn is_of_service(url: &Url) -> bool {
    let Some(site) = site(url) else {
        return false;
    };
    // Apple's services share apple.com with everything else Apple does.
    if site == "apple.com" {
        return is_player(url);
    }
    PLAYERS
        .iter()
        .any(|host| *host == site || host.ends_with(&format!(".{site}")))
}

/// True for a page that signs people in to other sites. Prime Video signs in on
/// Amazon's own sites, under `/ap/`.
pub(crate) fn signs_in(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    SIGN_IN.contains(&host) || (host.starts_with("www.amazon.") && url.path().starts_with("/ap/"))
}

/// True when both pages belong to one site, such as `open.` and `www.spotify.com`.
pub(crate) fn same_site(a: &Url, b: &Url) -> bool {
    site(a).is_some_and(|a| site(b).as_ref() == Some(&a))
}

fn site(url: &Url) -> Option<String> {
    psl::domain_str(url.host_str()?).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_open_in_webkit() {
        for url in [
            "https://open.spotify.com/",
            "https://open.spotify.com/track/1?si=2",
            "https://netflix.com/browse",
            "https://WWW.NETFLIX.COM/watch/1",
            "https://music.apple.com/gb/new",
        ] {
            assert!(is_streaming(url), "{url}");
        }
    }

    #[test]
    fn everything_else_stays_in_chromium() {
        for url in [
            "",
            "about:blank",
            "http://open.spotify.com/",
            "https://open.spotify.com:8443/",
            "https://accounts.spotify.com/authorize?client_id=1",
            "https://www.spotify.com/account",
            "https://open.spotify.com.evil.test/",
            "https://notnetflix.com/",
            "https://help.netflix.com/",
            "https://www.apple.com/",
            "https://example.com/?u=https://open.spotify.com/",
            "https://user@example.com/open.spotify.com",
        ] {
            assert!(!is_streaming(url), "{url}");
        }
    }

    #[test]
    fn a_service_includes_its_sign_in_pages() {
        let of = |u: &str| is_of_service(&Url::parse(u).unwrap());
        assert!(of("https://accounts.spotify.com/login"));
        assert!(of("https://help.netflix.com/"));
        assert!(of("https://tv.apple.com/"));
        assert!(!of("https://www.apple.com/"));
        assert!(!of("https://com/"));
        assert!(!of("https://example.com/"));
    }
}
