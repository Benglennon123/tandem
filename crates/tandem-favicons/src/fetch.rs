//! Fetching one site's icon over HTTP, without loading the page in an engine.
//!
//! Reads the start of the site's home page for icon links, then tries the best
//! few in turn, keeping the ones that read on light and dark tiles (see
//! [`crate::variants`]). Every request has a timeout and a body limit, and no
//! cookies are sent.

use std::io::Read as _;
use std::time::Duration;

use url::Url;

use crate::FaviconsError;
use crate::cache::Outcome;
use crate::parse::{Candidate, TARGET_PX, icon_links, push_any, ranked};
use crate::variants::{Tiles, pick};

/// Longest wait to connect to a site.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
/// Longest wait for one whole request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// Most of the home page read. The head comes first; the rest is not needed.
const PAGE_MAX_BYTES: u64 = 256 * 1024;
/// Largest icon kept. Real ones are a few kilobytes.
const ICON_MAX_BYTES: u64 = 512 * 1024;
/// Most icon URLs tried for one site. Room for an icon, a dark icon and a
/// couple of stand-ins when neither reads.
const MAX_TRIES: usize = 6;

/// A blocking HTTP client for icon fetches. Share one per thread.
#[derive(Debug, Clone)]
pub struct Fetcher {
    client: reqwest::blocking::Client,
}

impl Fetcher {
    /// Builds the client.
    ///
    /// # Errors
    ///
    /// When the TLS setup fails.
    pub fn new() -> Result<Self, FaviconsError> {
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .user_agent(concat!("tandem/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self { client })
    }

    /// Finds the icons for the site of `page`, for light and dark `tiles`.
    #[must_use]
    pub fn site_icon(&self, page: &str, tiles: &Tiles) -> Outcome {
        let Some(home) = home_of(page) else {
            return Outcome::Failed;
        };
        let mut reached = false;
        let candidates: Vec<Candidate> =
            match self.get(&home, "text/html,*/*;q=0.8", PAGE_MAX_BYTES) {
                Some((base, body)) => {
                    reached = true;
                    let html = String::from_utf8_lossy(&body);
                    let mut candidates = ranked(&icon_links(&html, &base), &base, TARGET_PX);
                    // A redirect to another origin: its icons come first, but the
                    // original origin's favicon.ico is worth a try too.
                    if let Ok(ico) = home.join("/favicon.ico") {
                        push_any(&mut candidates, ico);
                    }
                    candidates
                }
                None => {
                    let mut candidates = Vec::new();
                    if let Ok(ico) = home.join("/favicon.ico") {
                        push_any(&mut candidates, ico);
                    }
                    candidates
                }
            };
        let picked = pick(&candidates, tiles, MAX_TRIES, |url| {
            self.get(url, "image/*,*/*;q=0.8", ICON_MAX_BYTES)
                .map(|(_, b)| b)
        });
        match picked.icon {
            Some(icon) => {
                tracing::debug!(page, dark = icon.dark.is_some(), "site icon found");
                Outcome::Found(icon)
            }
            None if reached || picked.reached => Outcome::Missing,
            None => Outcome::Failed,
        }
    }

    /// GETs `url` and reads up to `max` bytes of a successful answer. Returns the
    /// final URL after redirects with the body. `None` on any failure.
    fn get(&self, url: &Url, accept: &str, max: u64) -> Option<(Url, Vec<u8>)> {
        let response = match self
            .client
            .get(url.clone())
            .header(reqwest::header::ACCEPT, accept)
            .send()
        {
            Ok(r) => r,
            Err(error) => {
                tracing::debug!(%url, %error, "icon fetch failed");
                return None;
            }
        };
        if !response.status().is_success() {
            tracing::debug!(%url, status = %response.status(), "icon fetch refused");
            return None;
        }
        let base = response.url().clone();
        let mut body = Vec::new();
        // A cut-off read still holds the head, which is all a page is read for.
        if let Err(error) = response.take(max).read_to_end(&mut body) {
            tracing::debug!(%url, %error, "icon fetch cut off");
        }
        Some((base, body))
    }
}

/// The home page of `page`'s origin. `None` unless http or https.
#[must_use]
pub fn home_of(page: &str) -> Option<Url> {
    let url = Url::parse(page).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    url.join("/").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_the_origin_root() {
        let home = |p| home_of(p).map(String::from);
        assert_eq!(
            home("https://mail.google.com/mail/u/0/#inbox").as_deref(),
            Some("https://mail.google.com/")
        );
        assert_eq!(
            home("http://homeassistant.local:8123/lovelace?x=1").as_deref(),
            Some("http://homeassistant.local:8123/")
        );
        assert_eq!(home("about:blank"), None);
        assert_eq!(home("file:///tmp/a"), None);
    }
}
