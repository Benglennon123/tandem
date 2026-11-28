//! Fetching one site's icon over HTTP, without loading the page in an engine.
//!
//! Reads the start of the site's home page for icon links, then tries the best
//! few in turn until one is an image. Every request has a timeout and a body
//! limit, and no cookies are sent.

use std::io::Read as _;
use std::sync::Arc;
use std::time::Duration;

use url::Url;

use crate::FaviconsError;
use crate::cache::Outcome;
use crate::image::sniff;
use crate::parse::{TARGET_PX, icon_links, ranked};

/// Longest wait to connect to a site.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
/// Longest wait for one whole request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// Most of the home page read. The head comes first; the rest is not needed.
const PAGE_MAX_BYTES: u64 = 256 * 1024;
/// Largest icon kept. Real ones are a few kilobytes.
const ICON_MAX_BYTES: u64 = 512 * 1024;
/// Most icon URLs tried for one site.
const MAX_TRIES: usize = 4;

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

    /// Finds the icon for the site of `page`.
    #[must_use]
    pub fn site_icon(&self, page: &str) -> Outcome {
        let Some(home) = home_of(page) else {
            return Outcome::Failed;
        };
        let mut reached = false;
        let candidates = match self.get(&home, "text/html,*/*;q=0.8", PAGE_MAX_BYTES) {
            Some((base, body)) => {
                reached = true;
                let html = String::from_utf8_lossy(&body);
                let mut urls = ranked(&icon_links(&html, &base), &base, TARGET_PX);
                // A redirect to another origin: its icons come first, but the
                // original origin's favicon.ico is worth a try too.
                if let Ok(ico) = home.join("/favicon.ico")
                    && !urls.contains(&ico)
                {
                    urls.push(ico);
                }
                urls
            }
            None => home.join("/favicon.ico").into_iter().collect(),
        };
        for url in candidates.iter().take(MAX_TRIES) {
            if let Some((_, bytes)) = self.get(url, "image/*,*/*;q=0.8", ICON_MAX_BYTES) {
                reached = true;
                if sniff(&bytes).is_some() {
                    tracing::debug!(%url, "site icon found");
                    return Outcome::Found(Arc::from(bytes));
                }
            }
        }
        if reached {
            Outcome::Missing
        } else {
            Outcome::Failed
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
