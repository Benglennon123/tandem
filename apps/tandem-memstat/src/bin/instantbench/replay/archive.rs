//! The recording: every response the sites sent, kept on disk and found again
//! by address. Pure apart from reading and writing the files.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

/// One recorded response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// The full address it answered.
    pub(crate) url: String,
    /// The request's method. Recordings from before methods were kept hold
    /// only `GET`.
    #[serde(default = "get", skip_serializing_if = "is_get")]
    pub(crate) method: String,
    /// A hash of the request's body, for a `POST`, see [`body_key`]. Data
    /// calls such as GraphQL post different queries to one address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) body_key: Option<u64>,
    /// Its status.
    pub(crate) status: u16,
    /// The headers worth replaying, see [`keep_header`].
    pub(crate) headers: Vec<(String, String)>,
    /// Its body's file under `bodies/`, if it had one.
    pub(crate) body: Option<String>,
    /// How long the live site took, for a replay that keeps the server's time.
    /// When the recording saw the request more than once, the last time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) timing: Option<Timing>,
    /// How long it took the first time the recording saw it, as a new
    /// visitor, when that was not the last. A server often answers a visitor
    /// with no cookies and a cold cache far slower than one returning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) first: Option<Timing>,
}

fn get() -> String {
    "GET".to_owned()
}

fn is_get(method: &str) -> bool {
    method == "GET"
}

/// How long a live response took, as Chromium saw it while recording.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Timing {
    /// From the request going out to the first byte of the response, in ms:
    /// the round trip and the server's own time.
    pub(crate) ttfb_ms: f64,
    /// The TCP and TLS handshakes, in ms, if this request opened a connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) connect_ms: Option<f64>,
    /// When the body arrived: the bytes so far and the ms after the first
    /// byte, in order. A document a server renders as it goes arrives in
    /// pieces. Empty when it came at once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) chunks: Vec<(u64, f64)>,
}

/// Headers replayed as recorded. The rest describe the connection or the
/// encoding, which the replay sets itself. `date` and `age` are dropped, so a
/// response counts as fresh from when it is replayed.
pub(crate) fn keep_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "content-type"
            | "cache-control"
            | "expires"
            | "last-modified"
            | "etag"
            | "location"
            | "vary"
            | "set-cookie"
            | "access-control-allow-origin"
            | "access-control-allow-credentials"
            | "access-control-allow-headers"
            | "access-control-allow-methods"
            | "timing-allow-origin"
            | "content-security-policy"
            | "cross-origin-opener-policy"
            | "cross-origin-embedder-policy"
            | "cross-origin-resource-policy"
            | "link"
            | "x-frame-options"
            | "service-worker-allowed"
    )
}

/// A request body's key: 64-bit FNV-1a, enough to tell one query from
/// another on the same address.
pub(crate) fn body_key(body: &[u8]) -> u64 {
    body.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The address without its query or fragment.
fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// The host of an address or a `CONNECT` target, without the default port.
pub(crate) fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_suffix(":443").unwrap_or(host)
}

/// The lookup key of a method, an address and a body.
fn key(method: &str, url: &str, body: Option<u64>) -> String {
    match body {
        Some(hash) => format!("{method} {url} #{hash:x}"),
        None => format!("{method} {url}"),
    }
}

/// The recording, ready to answer requests.
#[derive(Debug, Default)]
pub(crate) struct Archive {
    entries: Vec<Entry>,
    exact: HashMap<String, usize>,
    by_url: HashMap<String, usize>,
    by_path: HashMap<String, usize>,
    /// Each host's recorded handshakes, in ms.
    connects: HashMap<String, Vec<f64>>,
}

impl Archive {
    /// An archive of `entries`. A later entry for the same request wins.
    pub(crate) fn new(entries: Vec<Entry>) -> Archive {
        let mut archive = Archive::default();
        for entry in entries {
            archive.add(entry);
        }
        archive
    }

    /// Adds `entry`, replacing one for the same request. The replaced one's
    /// first timing is kept as the new one's.
    pub(crate) fn add(&mut self, mut entry: Entry) {
        let at = self.entries.len();
        if entry.first.is_none()
            && let Some(old) = self
                .exact
                .get(&key(&entry.method, &entry.url, entry.body_key))
                .and_then(|&i| self.entries.get(i))
        {
            entry.first = old.first.clone().or_else(|| old.timing.clone());
        }
        let method = entry.method.as_str();
        self.exact
            .insert(key(method, &entry.url, entry.body_key), at);
        self.by_url.insert(key(method, &entry.url, None), at);
        self.by_path
            .entry(key(method, without_query(&entry.url), None))
            .or_insert(at);
        if let Some(ms) = entry.timing.as_ref().and_then(|t| t.connect_ms) {
            self.connects
                .entry(host_of(&entry.url).to_owned())
                .or_default()
                .push(ms);
        }
        self.entries.push(entry);
    }

    /// The response for a `method` request to `url` with a body hashed to
    /// `body`: recorded for that request, or else for the same address with
    /// another body, or else with another query, as cache-busting queries
    /// change each load. A `HEAD` finds a `GET`.
    pub(crate) fn find(&self, method: &str, url: &str, body: Option<u64>) -> Option<&Entry> {
        let method = if method == "HEAD" { "GET" } else { method };
        let at = self
            .exact
            .get(&key(method, url, body))
            .or_else(|| self.by_url.get(&key(method, url, None)))
            .or_else(|| self.by_path.get(&key(method, without_query(url), None)))?;
        self.entries.get(*at)
    }

    /// The median handshake recorded for `host`, in ms, if any was.
    pub(crate) fn connect_ms(&self, host: &str) -> Option<f64> {
        let mut all = self.connects.get(host_of(host))?.clone();
        all.sort_by(f64::total_cmp);
        all.get(all.len() / 2).copied()
    }

    /// How many responses it holds.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Reads the archive in `dir`.
    pub(crate) fn read(dir: &Path) -> anyhow::Result<Archive> {
        let path = dir.join("index.json");
        let text = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "reading {}. Record the sites first with `just instant-bench --record`, \
                 adding `--open` for the open benchmark",
                path.display()
            )
        })?;
        Ok(Archive::new(serde_json::from_str(&text)?))
    }

    /// Writes the index to `dir`. Bodies are written as they are recorded.
    pub(crate) fn write(&self, dir: &Path) -> anyhow::Result<()> {
        // Only the entry each request resolves to.
        let kept: Vec<&Entry> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| self.exact.get(&key(&e.method, &e.url, e.body_key)) == Some(i))
            .map(|(_, e)| e)
            .collect();
        std::fs::write(dir.join("index.json"), serde_json::to_string(&kept)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, status: u16) -> Entry {
        Entry {
            url: url.into(),
            method: "GET".into(),
            body_key: None,
            status,
            headers: Vec::new(),
            body: None,
            timing: None,
            first: None,
        }
    }

    #[test]
    fn exact_addresses_win_then_the_same_path() {
        let archive = Archive::new(vec![
            entry("https://a.org/x.js?v=1", 200),
            entry("https://a.org/x.js?v=2", 201),
            entry("https://a.org/", 202),
        ]);
        assert_eq!(
            archive
                .find("GET", "https://a.org/x.js?v=2", None)
                .map(|e| e.status),
            Some(201)
        );
        assert_eq!(
            archive
                .find("GET", "https://a.org/x.js?t=99", None)
                .map(|e| e.status),
            Some(200)
        );
        assert_eq!(
            archive
                .find("HEAD", "https://a.org/#top", None)
                .map(|e| e.status),
            Some(202)
        );
        assert!(archive.find("GET", "https://b.org/", None).is_none());
    }

    #[test]
    fn a_later_recording_replaces_an_earlier_one() -> anyhow::Result<()> {
        let archive = Archive::new(vec![
            entry("https://a.org/", 200),
            entry("https://a.org/", 301),
        ]);
        assert_eq!(
            archive
                .find("GET", "https://a.org/", None)
                .map(|e| e.status),
            Some(301)
        );
        let dir = tempfile::tempdir()?;
        archive.write(dir.path())?;
        assert_eq!(Archive::read(dir.path())?.len(), 1);
        Ok(())
    }

    #[test]
    fn posts_find_their_body_then_any_body_on_the_address() {
        let post = |body: &[u8], status| Entry {
            method: "POST".into(),
            body_key: Some(body_key(body)),
            ..entry("https://a.org/graphql", status)
        };
        let archive = Archive::new(vec![post(b"{q:1}", 201), post(b"{q:2}", 202)]);
        let find = |body: &[u8]| {
            archive
                .find("POST", "https://a.org/graphql", Some(body_key(body)))
                .map(|e| e.status)
        };
        assert_eq!(find(b"{q:1}"), Some(201));
        assert_eq!(find(b"{q:2}"), Some(202));
        // An unseen body gets the last one recorded for the address.
        assert_eq!(find(b"{q:3}"), Some(202));
        assert!(archive.find("GET", "https://a.org/graphql", None).is_none());
    }

    #[test]
    fn a_request_seen_again_keeps_its_first_timing() {
        let timed = |ttfb_ms| Entry {
            timing: Some(Timing {
                ttfb_ms,
                ..Timing::default()
            }),
            ..entry("https://a.org/", 200)
        };
        let archive = Archive::new(vec![timed(800.0), timed(20.0), timed(25.0)]);
        let found = archive.find("GET", "https://a.org/", None);
        assert_eq!(
            found.and_then(|e| e.timing.as_ref()).map(|t| t.ttfb_ms),
            Some(25.0)
        );
        assert_eq!(
            found.and_then(|e| e.first.as_ref()).map(|t| t.ttfb_ms),
            Some(800.0)
        );
    }

    #[test]
    fn a_hosts_handshake_is_its_median_recorded_one() {
        let timed = |url: &str, connect: Option<f64>| Entry {
            timing: Some(Timing {
                ttfb_ms: 10.0,
                connect_ms: connect,
                chunks: Vec::new(),
            }),
            ..entry(url, 200)
        };
        let archive = Archive::new(vec![
            timed("https://a.org/1", Some(30.0)),
            timed("https://a.org/2", None),
            timed("https://a.org/3", Some(90.0)),
            timed("https://a.org/4", Some(40.0)),
        ]);
        assert_eq!(archive.connect_ms("a.org:443"), Some(40.0));
        assert_eq!(archive.connect_ms("b.org:443"), None);
        assert_eq!(host_of("https://a.org:8443/x?y"), "a.org:8443");
    }

    #[test]
    fn old_recordings_read_as_gets_without_timing() -> anyhow::Result<()> {
        let old: Vec<Entry> = serde_json::from_str(
            r#"[{"url":"https://a.org/","status":200,"headers":[],"body":null}]"#,
        )?;
        assert_eq!(old[0].method, "GET");
        assert!(old[0].timing.is_none());
        assert!(!serde_json::to_string(&old)?.contains("method"));
        Ok(())
    }

    #[test]
    fn connection_headers_are_not_replayed() {
        assert!(keep_header("Cache-Control"));
        assert!(keep_header("location"));
        assert!(!keep_header("content-encoding"));
        assert!(!keep_header("content-length"));
        assert!(!keep_header("date"));
        assert!(!keep_header("strict-transport-security"));
    }
}
