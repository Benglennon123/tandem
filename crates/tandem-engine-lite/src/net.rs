//! Network layer for the light engine.
//!
//! [`Fetcher`] does HTTP(S) GETs for documents and scripts. reqwest supplies the transport,
//! TLS with the platform's trust store, and gzip, deflate, Brotli and zstd decoding. This
//! module does the browser parts on top:
//!
//! - Redirects, followed by hand so cookies apply to every hop.
//! - Cookies, read with `SessionStore::cookie_header` and written with
//!   `SessionStore::set_cookie_header`, so both engines see one jar.
//! - Charset detection for HTML: BOM, then the `Content-Type` charset, then a `<meta>`
//!   prescan, then UTF-8 if valid, else windows-1252.
//!
//! Responses the light engine cannot show, such as PDFs or images, come back as
//! [`LiteError::Unsupported`] so the broker escalates to CEF.

use std::sync::Arc;
use std::time::Duration;

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use reqwest::header::{self, HeaderMap, HeaderValue};
use tandem_core::SessionId;
use tandem_session::SessionStore;
use url::Url;

use crate::error::LiteError;

/// Most redirects followed for one fetch. Matches Chromium and Firefox.
pub const MAX_REDIRECTS: usize = 20;

/// Largest body read for one response, in bytes.
pub const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

/// The `User-Agent` the light engine sends.
pub const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 ",
    "(KHTML, like Gecko) tandem/",
    env!("CARGO_PKG_VERSION"),
    " Safari/537.36"
);

const ACCEPT_DOCUMENT: &str =
    "text/html,application/xhtml+xml,application/xml;q=0.9,text/plain;q=0.8,*/*;q=0.5";
const ACCEPT_SCRIPT: &str = "*/*";

/// What a fetch is for. It sets the `Accept` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// A top-level page load.
    Document,
    /// A classic `<script src>`.
    Script,
}

/// A response after redirects and decompression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// The URL that answered, after redirects. Keeps the requested fragment.
    pub url: Url,
    /// HTTP status code of the final response.
    pub status: u16,
    /// The `Content-Type` essence, lowercased, for example `text/html`.
    pub mime: Option<String>,
    /// The `charset` parameter of `Content-Type`, if any.
    pub charset: Option<String>,
    /// The decoded body bytes.
    pub body: Vec<u8>,
}

impl Response {
    /// Whether the body should be parsed as HTML.
    ///
    /// A missing `Content-Type` counts as HTML, like a browser sniffing markup.
    #[must_use]
    pub fn is_html(&self) -> bool {
        matches!(
            self.mime.as_deref(),
            None | Some("text/html" | "application/xhtml+xml")
        )
    }

    /// Whether the body is plain text.
    #[must_use]
    pub fn is_text(&self) -> bool {
        self.mime.as_deref() == Some("text/plain")
    }

    /// The body as HTML text, with the charset rules a browser uses.
    #[must_use]
    pub fn html_text(&self) -> String {
        decode_html(&self.body, self.charset.as_deref())
    }

    /// The body as text, using the BOM or `Content-Type` charset, else UTF-8.
    #[must_use]
    pub fn text(&self) -> String {
        let encoding = self
            .charset
            .as_deref()
            .and_then(|c| Encoding::for_label(c.as_bytes()))
            .unwrap_or(UTF_8);
        let (text, _, _) = encoding.decode(&self.body);
        text.into_owned()
    }
}

/// HTTP client bound to the session store. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Fetcher {
    client: Result<reqwest::Client, String>,
    sessions: Arc<SessionStore>,
}

impl Fetcher {
    /// Creates a fetcher that reads and writes cookies through `sessions`.
    ///
    /// If the HTTP client cannot start, every fetch returns [`LiteError::Client`].
    #[must_use]
    pub fn new(sessions: Arc<SessionStore>) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| {
                tracing::error!(error = %e, "http client failed to start");
                e.to_string()
            });
        Self { client, sessions }
    }

    /// GETs `url` for `session`, following redirects and storing cookies on each hop.
    ///
    /// `referrer` is sent as `Referer` on the first request, if given.
    ///
    /// # Errors
    /// [`LiteError::Unsupported`] for a scheme other than http or https, including a
    /// redirect to one. Other variants for network failures, redirect loops and oversized
    /// bodies.
    pub async fn fetch(
        &self,
        session: SessionId,
        url: &Url,
        dest: Destination,
        referrer: Option<&Url>,
    ) -> Result<Response, LiteError> {
        let client = self
            .client
            .as_ref()
            .map_err(|e| LiteError::Client(e.clone()))?;
        let mut current = url.clone();
        let mut referrer = referrer.cloned();
        for _ in 0..=MAX_REDIRECTS {
            check_scheme(&current)?;
            let response = self
                .send(client, session, &current, dest, referrer.as_ref())
                .await?;
            self.store_cookies(session, &current, response.headers());

            let status = response.status();
            if status.is_redirection() && status != reqwest::StatusCode::NOT_MODIFIED {
                let next = redirect_target(&current, response.headers())?;
                tracing::debug!(%session, from = %current, to = %next, status = status.as_u16(), "redirect");
                // Like a browser, the referrer for the next hop is the URL that redirected.
                referrer = Some(current);
                current = next;
                continue;
            }
            return read_response(current, response).await;
        }
        Err(LiteError::TooManyRedirects(url.clone()))
    }

    async fn send(
        &self,
        client: &reqwest::Client,
        session: SessionId,
        url: &Url,
        dest: Destination,
        referrer: Option<&Url>,
    ) -> Result<reqwest::Response, LiteError> {
        let accept = match dest {
            Destination::Document => ACCEPT_DOCUMENT,
            Destination::Script => ACCEPT_SCRIPT,
        };
        let mut request = client
            .get(url.clone())
            .header(header::ACCEPT, accept)
            .header(header::ACCEPT_LANGUAGE, "en-US,en;q=0.9");
        match self.sessions.cookie_header(session, url) {
            Ok(Some(cookies)) => request = request.header(header::COOKIE, cookies),
            Ok(None) => {}
            Err(e) => tracing::debug!(%url, error = %e, "no cookies for url"),
        }
        if let Some(referrer) = referrer.and_then(|r| referrer_value(r, url)) {
            request = request.header(header::REFERER, referrer);
        }
        request.send().await.map_err(|e| LiteError::Request {
            url: url.clone(),
            reason: error_chain(&e),
        })
    }

    fn store_cookies(&self, session: SessionId, url: &Url, headers: &HeaderMap) {
        for value in headers.get_all(header::SET_COOKIE) {
            let Ok(value) = value.to_str() else {
                tracing::debug!(%url, "set-cookie is not ascii, skipped");
                continue;
            };
            if let Err(e) = self.sessions.set_cookie_header(session, url, value) {
                tracing::debug!(%url, error = %e, "cookie rejected");
            }
        }
    }
}

fn check_scheme(url: &Url) -> Result<(), LiteError> {
    match url.scheme() {
        "http" | "https" => Ok(()),
        other => Err(LiteError::unsupported(format!("{other}: url"))),
    }
}

/// The URL a redirect points at, keeping the original fragment if the new one has none.
fn redirect_target(from: &Url, headers: &HeaderMap) -> Result<Url, LiteError> {
    let location = headers
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| LiteError::BadRedirect(from.clone()))?;
    let mut next = from
        .join(location)
        .map_err(|_| LiteError::BadRedirect(from.clone()))?;
    if next.fragment().is_none() {
        next.set_fragment(from.fragment());
    }
    Ok(next)
}

/// `Referer` value under the default `strict-origin-when-cross-origin` policy.
///
/// Same origin sends the full URL without fragment or credentials. Cross origin sends only
/// the origin. A step down from https to http sends nothing.
fn referrer_value(referrer: &Url, target: &Url) -> Option<HeaderValue> {
    if referrer.scheme() == "https" && target.scheme() != "https" {
        return None;
    }
    if referrer.origin() != target.origin() {
        let origin = referrer.origin().ascii_serialization();
        return HeaderValue::from_str(&format!("{origin}/")).ok();
    }
    let mut url = referrer.clone();
    url.set_fragment(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    HeaderValue::from_str(url.as_str()).ok()
}

async fn read_response(url: Url, mut response: reqwest::Response) -> Result<Response, LiteError> {
    let status = response.status().as_u16();
    let (mime, charset) = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(parse_content_type)
        .unwrap_or_default();
    if response
        .content_length()
        .is_some_and(|len| len > MAX_BODY_BYTES as u64)
    {
        return Err(LiteError::TooLarge(url));
    }
    let mut body = Vec::new();
    loop {
        let chunk = response.chunk().await.map_err(|e| LiteError::Request {
            url: url.clone(),
            reason: error_chain(&e),
        })?;
        let Some(chunk) = chunk else { break };
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(LiteError::TooLarge(url));
        }
        body.extend_from_slice(&chunk);
    }
    tracing::debug!(%url, status, mime = mime.as_deref().unwrap_or(""), bytes = body.len(), "fetched");
    Ok(Response {
        url,
        status,
        mime,
        charset,
        body,
    })
}

/// An error and its sources, joined, since reqwest's top-level message is vague.
fn error_chain(err: &dyn std::error::Error) -> String {
    let mut out = err.to_string();
    let mut source = err.source();
    while let Some(e) = source {
        out.push_str(": ");
        out.push_str(&e.to_string());
        source = e.source();
    }
    out
}

/// Splits a `Content-Type` value into its lowercased essence and `charset` parameter.
#[must_use]
pub fn parse_content_type(value: &str) -> (Option<String>, Option<String>) {
    let mut parts = value.split(';');
    let essence = parts
        .next()
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| e.contains('/'));
    let charset = parts.find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| v.trim().trim_matches('"').to_owned())
            .filter(|v| !v.is_empty())
    });
    (essence, charset)
}

/// Decodes an HTML body the way a browser picks its encoding.
///
/// Order: byte order mark, `Content-Type` charset, `<meta>` prescan of the first 1024 bytes,
/// then UTF-8 if the bytes are valid UTF-8, else windows-1252.
#[must_use]
pub fn decode_html(body: &[u8], header_charset: Option<&str>) -> String {
    let encoding = Encoding::for_bom(body)
        .map(|(e, _)| e)
        .or_else(|| header_charset.and_then(|c| Encoding::for_label(c.as_bytes())))
        .or_else(|| meta_charset(body))
        .unwrap_or_else(|| {
            if std::str::from_utf8(body).is_ok() {
                UTF_8
            } else {
                WINDOWS_1252
            }
        });
    // `decode` sniffs the BOM again and strips it.
    let (text, used, _) = encoding.decode(body);
    tracing::trace!(encoding = used.name(), "html decoded");
    text.into_owned()
}

/// The charset a `<meta>` tag in the first 1024 bytes declares, if any.
///
/// A simplified version of the HTML prescan. It finds `<meta` tags and reads either a
/// `charset` attribute or a `charset=` inside a `content` attribute. A UTF-16 declaration
/// means UTF-8, as the spec says, since the bytes were readable as ASCII.
fn meta_charset(body: &[u8]) -> Option<&'static Encoding> {
    let head = &body[..body.len().min(1024)];
    let lower: Vec<u8> = head.iter().map(u8::to_ascii_lowercase).collect();
    let mut at = 0;
    while let Some(start) = find(&lower[at..], b"<meta").map(|i| i + at) {
        let end = find(&lower[start..], b">").map_or(lower.len(), |i| i + start);
        let tag = &lower[start..end];
        if let Some(i) = find(tag, b"charset") {
            let rest = &tag[i + b"charset".len()..];
            let rest = trim_start(rest);
            if let Some(rest) = rest.strip_prefix(b"=") {
                let value = trim_start(rest);
                let value = value
                    .strip_prefix(b"\"")
                    .or_else(|| value.strip_prefix(b"'"))
                    .unwrap_or(value);
                let len = value
                    .iter()
                    .position(|b| {
                        matches!(b, b'"' | b'\'' | b';' | b'/' | b'>') || b.is_ascii_whitespace()
                    })
                    .unwrap_or(value.len());
                if let Some(enc) = Encoding::for_label(&value[..len]) {
                    if enc == encoding_rs::UTF_16LE || enc == encoding_rs::UTF_16BE {
                        return Some(UTF_8);
                    }
                    if enc == encoding_rs::X_USER_DEFINED {
                        return Some(WINDOWS_1252);
                    }
                    return Some(enc);
                }
            }
        }
        at = end;
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn trim_start(bytes: &[u8]) -> &[u8] {
    let skip = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    &bytes[skip..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_type_parts() {
        assert_eq!(
            parse_content_type("Text/HTML; Charset=\"Shift_JIS\""),
            (Some("text/html".into()), Some("Shift_JIS".into()))
        );
        assert_eq!(
            parse_content_type("application/pdf"),
            (Some("application/pdf".into()), None)
        );
        assert_eq!(parse_content_type("nonsense"), (None, None));
    }

    #[test]
    fn charset_from_bom_header_meta_and_fallback() {
        // BOM wins over the header.
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice("é".as_bytes());
        assert_eq!(decode_html(&bom, Some("windows-1252")), "é");

        // Header charset.
        let (latin, _, _) = WINDOWS_1252.encode("café");
        assert_eq!(decode_html(&latin, Some("iso-8859-1")), "café");

        // Meta charset, both forms.
        let mut doc = b"<html><head><meta charset='shift_jis'></head>".to_vec();
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode("日本");
        doc.extend_from_slice(&sjis);
        assert!(decode_html(&doc, None).ends_with("日本"));
        let mut doc =
            b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\">"
                .to_vec();
        doc.extend_from_slice(&latin);
        assert!(decode_html(&doc, None).ends_with("café"));

        // A UTF-16 meta means UTF-8.
        let doc = "<meta charset=utf-16>é".as_bytes();
        assert!(decode_html(doc, None).ends_with('é'));

        // No declaration: UTF-8 if valid, else windows-1252.
        assert_eq!(decode_html("ü".as_bytes(), None), "ü");
        assert_eq!(decode_html(&latin, None), "café");
    }

    #[test]
    fn redirect_keeps_fragment_and_resolves_relative() {
        let from = Url::parse("https://a.test/x/y#top").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::LOCATION, HeaderValue::from_static("../z"));
        assert_eq!(
            redirect_target(&from, &headers).unwrap().as_str(),
            "https://a.test/z#top"
        );
        headers.insert(header::LOCATION, HeaderValue::from_static("/w#end"));
        assert_eq!(
            redirect_target(&from, &headers).unwrap().as_str(),
            "https://a.test/w#end"
        );
        assert!(redirect_target(&from, &HeaderMap::new()).is_err());
    }

    #[test]
    fn referrer_policy() {
        let page = Url::parse("https://a.test/p?q=1#frag").unwrap();
        let same = Url::parse("https://a.test/next").unwrap();
        let cross = Url::parse("https://b.test/").unwrap();
        let down = Url::parse("http://a.test/").unwrap();
        assert_eq!(
            referrer_value(&page, &same).unwrap(),
            "https://a.test/p?q=1"
        );
        assert_eq!(referrer_value(&page, &cross).unwrap(), "https://a.test/");
        assert!(referrer_value(&page, &down).is_none());
    }

    #[test]
    fn other_schemes_are_unsupported() {
        let err = check_scheme(&Url::parse("ftp://a.test/").unwrap()).unwrap_err();
        assert!(matches!(err, LiteError::Unsupported(_)));
    }
}
