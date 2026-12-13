//! Replays recorded sites locally, so runs repeat and need no network.
//!
//! Browsers reach the replay as their HTTP proxy. For an `https` site they ask
//! it to connect, and it answers the TLS itself with a key both browsers are
//! told to trust by its hash, `--ignore-certificate-errors-spki-list`, as
//! Chromium's own Web Page Replay does. A request the recording lacks gets a
//! 404.
//!
//! It paces answers one of two ways, see [`Pace`]. The link and tab phases
//! use a fixed round trip, so network noise never swamps a difference of a few
//! ms. The open benchmark keeps each response's recorded server time and the
//! pieces a streamed body arrived in, since a server's own time is most of
//! what an app's return visit waits for, and speaks HTTP/2 as live sites do.
mod answer;
pub(crate) mod archive;
pub(crate) mod capture;
pub(crate) mod record;
mod serve;

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, bail};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use self::archive::Archive;

/// The round trip added to each request by default, in ms.
pub(crate) const DEFAULT_RTT_MS: u64 = 50;

/// Requests the recording lacked, for the log.
static MISSES: AtomicUsize = AtomicUsize::new(0);

/// Whether a site's first visit is running, which answers with the first
/// timing the recording kept. See [`archive::Entry::first`].
static FIRST_VISIT: AtomicBool = AtomicBool::new(false);

/// Says whether the visits from now on are a site's first.
pub(crate) fn set_first_visit(first: bool) {
    FIRST_VISIT.store(first, Ordering::Relaxed);
}

/// Whether a site's first visit is running.
fn first_visit() -> bool {
    FIRST_VISIT.load(Ordering::Relaxed)
}

/// Every request so far, until taken.
static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

/// One request a browser sent the site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    /// Its full address.
    pub(crate) url: String,
    /// Whether it was a prefetch: `Sec-Purpose: prefetch`.
    pub(crate) prefetch: bool,
    /// Whether the recording lacked it.
    pub(crate) missed: bool,
    /// Whether a page sent it, rather than the browser's own services, by
    /// its `Sec-Fetch-Mode` header.
    pub(crate) page: bool,
}

/// The requests since the last call.
pub(crate) fn take_requests() -> Vec<Request> {
    REQUESTS
        .lock()
        .map(|mut r| std::mem::take(&mut *r))
        .unwrap_or_default()
}

/// Where the benchmark keeps what it shares across checkouts.
fn cache_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    home.join("Library/Caches/tandem-instant-bench")
}

/// The recording, shared by every checkout on the Mac, so all compare alike.
pub(crate) fn archive_dir() -> PathBuf {
    cache_dir().join("archive")
}

/// The open benchmark's recording, apart from the link phase's, as it keeps
/// each response's timing.
pub(crate) fn open_archive_dir() -> PathBuf {
    cache_dir().join("open-archive")
}

/// A running replay.
pub(crate) struct Server {
    port: u16,
    spki: String,
}

impl Server {
    /// The switches that send a browser's requests here and trust its key.
    pub(crate) fn switches(&self) -> Vec<String> {
        vec![
            format!("--proxy-server=127.0.0.1:{}", self.port),
            format!("--ignore-certificate-errors-spki-list={}", self.spki),
        ]
    }
}

/// Page requests the recording lacked so far.
pub(crate) fn misses() -> usize {
    MISSES.load(Ordering::Relaxed)
}

/// How the replay paces its answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pace {
    /// Every request waits one round trip, and each new connection two more,
    /// for the TCP and TLS handshakes. HTTP/1.1 only.
    Fixed {
        /// The round trip.
        rtt: Duration,
    },
    /// Each response waits its recorded time to first byte, the live round
    /// trip and the server's time, and its body goes out in the pieces and at
    /// the times it arrived. A site's first visit gets the timing of the first
    /// time the recording saw each request, later visits the last. A host's handshakes take its recorded time.
    /// HTTP/2, or HTTP/1.1 for a browser that asks. A response recorded
    /// without timing waits `rtt`, a handshake without two.
    Recorded {
        /// The round trip for what the recording did not time.
        rtt: Duration,
    },
}

impl Pace {
    /// The round trip for what the recording did not time.
    pub(crate) fn rtt(self) -> Duration {
        match self {
            Pace::Fixed { rtt } | Pace::Recorded { rtt } => rtt,
        }
    }
}

/// Starts replaying the recording in `dir`, paced by `pace`, until the
/// process exits.
pub(crate) fn serve(dir: &Path, pace: Pace) -> anyhow::Result<Server> {
    let archive = Archive::read(dir)?;
    let (cert, key, spki) = certificate(&cache_dir().join("cert"))?;
    // rustls 0.23.48 deprecates ring for lacking post-quantum key exchange.
    // This server replays recorded pages to the bench on 127.0.0.1 only, so
    // that doesn't matter here, and aws-lc-rs would add a C build to the workspace.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(cert)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
        )?;
    config.alpn_protocols = match pace {
        Pace::Fixed { .. } => vec![b"http/1.1".to_vec()],
        Pace::Recorded { .. } => vec![b"h2".to_vec(), b"http/1.1".to_vec()],
    };
    let listener = TcpListener::bind("127.0.0.1:0").context("binding the replay")?;
    let port = listener.local_addr()?.port();
    tracing::info!(port, responses = archive.len(), ?pace, "replaying");
    serve::spawn(
        listener,
        serve::Shared {
            archive,
            bodies: dir.join("bodies"),
            tls: Arc::new(config),
            pace,
        },
    )?;
    Ok(Server { port, spki })
}

/// Closes every connection browsers hold open to the replay, so the next
/// page opens its own, as one does a while after the last visit.
pub(crate) fn drop_connections() {
    serve::drop_connections();
}

/// Notes one request a browser sent, for [`take_requests`] and [`misses`].
fn note(url: &str, purpose: Option<&str>, dest: Option<&str>, missed: bool, page: bool) {
    tracing::trace!(url, purpose, "request");
    if let Ok(mut log) = REQUESTS.lock() {
        log.push(Request {
            url: url.to_owned(),
            prefetch: loads_ahead(purpose, dest),
            missed,
            page,
        });
    }
    if missed && page {
        let count = MISSES.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::debug!(url, missed = count, "not in the recording");
    }
}

/// The method and target of a request head.
fn request_line(head: &str) -> anyhow::Result<(&str, &str)> {
    let mut words = head.split_whitespace();
    match (words.next(), words.next()) {
        (Some(method), Some(target)) => Ok((method, target)),
        _ => bail!("a bad request line"),
    }
}

/// Whether a request loads a page ahead: a prefetch, or the document of a
/// prerender. A prerendered page's own subresources say `prefetch;prerender`
/// too, but they are part of that one page.
fn loads_ahead(purpose: Option<&str>, dest: Option<&str>) -> bool {
    let Some(purpose) = purpose else {
        return false;
    };
    purpose.contains("prefetch") && (!purpose.contains("prerender") || dest == Some("document"))
}

/// A header's value in a request head.
fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// The replay's certificate, key and key hash, made once with `openssl` and
/// kept in `dir`.
fn certificate(dir: &Path) -> anyhow::Result<(Vec<u8>, Vec<u8>, String)> {
    let (cert, key, spki) = (
        dir.join("cert.der"),
        dir.join("key.der"),
        dir.join("spki.txt"),
    );
    if !spki.exists() {
        std::fs::create_dir_all(dir)?;
        let script = r#"set -e
openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 3650 -subj /CN=tandem-instant-bench 2>/dev/null
openssl x509 -in cert.pem -outform DER -out cert.der
openssl pkcs8 -topk8 -nocrypt -in key.pem -outform DER -out key.der
openssl x509 -in cert.pem -pubkey -noout | openssl pkey -pubin -outform DER | openssl dgst -sha256 -binary | openssl base64 > spki.txt"#;
        let status = Command::new("sh")
            .args(["-c", script])
            .current_dir(dir)
            .status()
            .context("running openssl")?;
        if !status.success() {
            bail!("openssl could not make the replay's certificate");
        }
    }
    Ok((
        std::fs::read(cert)?,
        std::fs::read(key)?,
        std::fs::read_to_string(spki)?.trim().to_owned(),
    ))
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_prerenders_subresources_are_not_pages_ahead() {
        assert!(loads_ahead(Some("prefetch"), Some("document")));
        assert!(loads_ahead(Some("prefetch;prerender"), Some("document")));
        assert!(!loads_ahead(Some("prefetch;prerender"), Some("script")));
        assert!(!loads_ahead(None, Some("document")));
    }
    use super::*;

    #[test]
    fn heads_give_their_request_line_and_headers() -> anyhow::Result<()> {
        let head = "GET /a?b HTTP/1.1\r\nHost: x.org\r\nContent-Length: 3\r\n";
        assert_eq!(request_line(head)?, ("GET", "/a?b"));
        assert_eq!(header(head, "content-length"), Some("3"));
        assert_eq!(header(head, "host"), Some("x.org"));
        Ok(())
    }
}
