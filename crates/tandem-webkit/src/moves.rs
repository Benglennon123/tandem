//! What a WebKit page does with a link, a redirect or a new window.
//!
//! One rule guides it: never break a sign-in halfway. Only a link the human clicks on
//! the service's own page leaves WebKit, as a new tab. Redirects, forms and scripts
//! stay, wherever they go, so a sign-in through Google or Apple comes back to the page
//! that started it.

use url::Url;

use crate::sites;

/// One main frame navigation, before it starts.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// The page now showing, if any.
    pub from: Option<&'a str>,
    /// Where it wants to go.
    pub to: &'a str,
    /// The human clicked a link.
    pub link: bool,
    /// The human held Command.
    pub command: bool,
    /// A navigation is already on its way, so this is most likely its redirect.
    pub redirect: bool,
}

/// What to do with a [`Step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    /// Load it here.
    Stay,
    /// Open it in a new tab, in the engine that suits it.
    NewTab,
    /// Do not load it: another app's scheme, or one a page may not open.
    Refuse,
}

/// Decides one navigation.
#[must_use]
pub fn decide(step: Step<'_>) -> Move {
    let Ok(to) = Url::parse(step.to) else {
        return Move::Refuse;
    };
    match to.scheme() {
        "https" | "http" => {}
        "about" | "blob" => return Move::Stay,
        _ => return Move::Refuse,
    }
    if !step.link || step.redirect {
        return Move::Stay;
    }
    if step.command {
        return Move::NewTab;
    }
    let leaves = step
        .from
        .and_then(|from| Url::parse(from).ok())
        .is_some_and(|from| {
            sites::is_of_service(&from) && !sites::same_site(&from, &to) && !sites::signs_in(&to)
        });
    if leaves { Move::NewTab } else { Move::Stay }
}

/// Where a page the page asks to open goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opens {
    /// A new tab, in the engine that suits it.
    Tab,
    /// A small window that keeps its opener, as a sign-in needs.
    Popup,
}

/// Decides a `window.open` or a `target=_blank` link. A script's window may be a
/// sign-in that reports back to its opener, so only a clicked link becomes a tab.
#[must_use]
pub fn opens(from: Option<&str>, to: &str, link: bool) -> Opens {
    let Ok(to) = Url::parse(to) else {
        return Opens::Popup;
    };
    if !link || !matches!(to.scheme(), "https" | "http") || sites::signs_in(&to) {
        return Opens::Popup;
    }
    if sites::is_player(&to) {
        return Opens::Tab;
    }
    // The service's own sign-in page, say, needs the cookies WebKit holds.
    let same = from
        .and_then(|from| Url::parse(from).ok())
        .is_some_and(|from| sites::same_site(&from, &to));
    if same { Opens::Popup } else { Opens::Tab }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYER: &str = "https://open.spotify.com/";

    fn click(from: &str, to: &str) -> Move {
        decide(Step {
            from: Some(from),
            to,
            link: true,
            command: false,
            redirect: false,
        })
    }

    #[test]
    fn a_link_off_the_service_opens_a_tab() {
        assert_eq!(click(PLAYER, "https://example.com/"), Move::NewTab);
        assert_eq!(
            click("https://www.netflix.com/browse", "https://example.com/"),
            Move::NewTab
        );
    }

    #[test]
    fn the_service_and_its_sign_in_stay() {
        assert_eq!(
            click(PLAYER, "https://accounts.spotify.com/login"),
            Move::Stay
        );
        let login = "https://accounts.spotify.com/login";
        assert_eq!(
            click(login, "https://accounts.google.com/o/oauth2"),
            Move::Stay
        );
        assert_eq!(click(login, "https://appleid.apple.com/auth"), Move::Stay);
        assert_eq!(
            click(
                "https://www.primevideo.com/",
                "https://www.amazon.co.uk/ap/signin"
            ),
            Move::Stay
        );
    }

    #[test]
    fn a_sign_in_elsewhere_is_never_cut_short() {
        // A link on the other site's page, and its way back.
        assert_eq!(
            click("https://accounts.google.com/", "https://example.com/next"),
            Move::Stay
        );
        let redirect = Step {
            from: Some(PLAYER),
            to: "https://sso.example.com/",
            link: true,
            command: false,
            redirect: true,
        };
        assert_eq!(decide(redirect), Move::Stay);
        let script = Step {
            link: false,
            redirect: false,
            ..redirect
        };
        assert_eq!(decide(script), Move::Stay);
    }

    #[test]
    fn command_click_opens_a_tab() {
        let step = Step {
            from: Some(PLAYER),
            to: "https://open.spotify.com/album/1",
            link: true,
            command: true,
            redirect: false,
        };
        assert_eq!(decide(step), Move::NewTab);
    }

    #[test]
    fn other_apps_and_local_files_do_not_open() {
        for to in [
            "spotify:track:1",
            "file:///etc/hosts",
            "data:text/html,x",
            "tandem://sign-in",
            "not a url",
        ] {
            assert_eq!(click(PLAYER, to), Move::Refuse, "{to}");
        }
        assert_eq!(click(PLAYER, "about:blank"), Move::Stay);
    }

    #[test]
    fn script_windows_keep_their_opener() {
        let from = Some(PLAYER);
        assert_eq!(
            opens(from, "https://accounts.google.com/x", false),
            Opens::Popup
        );
        assert_eq!(opens(from, "", false), Opens::Popup);
        assert_eq!(opens(from, "https://example.com/", false), Opens::Popup);
    }

    #[test]
    fn blank_target_links_open_tabs_unless_they_sign_in() {
        let from = Some(PLAYER);
        assert_eq!(opens(from, "https://example.com/", true), Opens::Tab);
        assert_eq!(
            opens(from, "https://open.spotify.com/album/1", true),
            Opens::Tab
        );
        assert_eq!(
            opens(from, "https://accounts.google.com/x", true),
            Opens::Popup
        );
        assert_eq!(
            opens(from, "https://accounts.spotify.com/login", true),
            Opens::Popup
        );
    }
}
