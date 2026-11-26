//! Inline completion: finishing a typed host from the best match.
//!
//! Typing `git` when the best match is github.com shows `github.com` in the
//! input with `hub.com` selected. Typing on replaces the selection, a delete key
//! removes it, and Return goes to the completed host.

use url::Url;

/// The rest of `url`'s host after `typed`, if the host starts with it.
///
/// `typed` must be a bare start of a host: no spaces, no scheme and no path. A
/// leading `www.` on the host may be skipped. Case is ignored, and the
/// completion keeps the host's own case. Gives `None` when nothing is left.
#[must_use]
pub fn host_completion(typed: &str, url: &str) -> Option<String> {
    if typed.is_empty()
        || typed
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '/' | ':' | '?' | '#'))
    {
        return None;
    }
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let bare = host.strip_prefix("www.").unwrap_or(host);
    [bare, host]
        .into_iter()
        .find_map(|h| rest_after(typed, h))
        .filter(|rest| !rest.is_empty())
}

/// `host` without its first `typed.len()` characters, if they match ignoring case.
fn rest_after(typed: &str, host: &str) -> Option<String> {
    let mut chars = host.chars();
    for t in typed.chars() {
        let h = chars.next()?;
        if !t.to_lowercase().eq(h.to_lowercase()) {
            return None;
        }
    }
    Some(chars.collect())
}

/// The page to open for a completed host: the scheme and host of `url`, with
/// no path.
#[must_use]
pub(super) fn origin(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{}://{host}{port}/", parsed.scheme()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_the_rest_of_the_host() {
        let gh = "https://github.com/rust-lang/rust";
        assert_eq!(host_completion("git", gh).as_deref(), Some("hub.com"));
        assert_eq!(host_completion("GitH", gh).as_deref(), Some("ub.com"));
        assert_eq!(
            host_completion("ex", "https://www.example.com/").as_deref(),
            Some("ample.com")
        );
        assert_eq!(
            host_completion("www.ex", "https://www.example.com/").as_deref(),
            Some("ample.com")
        );
    }

    #[test]
    fn leaves_other_input_alone() {
        let gh = "https://github.com/";
        assert_eq!(host_completion("github.com", gh), None, "nothing left");
        assert_eq!(host_completion("hub", gh), None, "not the start");
        assert_eq!(host_completion("git hub", gh), None);
        assert_eq!(host_completion("github.com/", gh), None);
        assert_eq!(host_completion("https://gi", gh), None);
        assert_eq!(host_completion("", gh), None);
        assert_eq!(host_completion("fi", "file:///tmp/a.html"), None);
    }

    #[test]
    fn origin_drops_the_path() {
        assert_eq!(
            origin("https://docs.rs/serde/latest").as_deref(),
            Some("https://docs.rs/")
        );
        assert_eq!(
            origin("http://localhost:8080/a").as_deref(),
            Some("http://localhost:8080/")
        );
    }
}
