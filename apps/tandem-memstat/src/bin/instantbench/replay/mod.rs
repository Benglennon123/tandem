//! Replays recorded sites locally, so runs repeat and need no network.
//!
//! Browsers reach the replay as their HTTP proxy. For an `https` site they ask
//! it to connect, and it answers the TLS itself with a key both browsers are
//! told to trust by its hash, `--ignore-certificate-errors-spki-list`, as
//! Chromium's own Web Page Replay does. Every request waits one fixed round
//! trip, and each new connection two more for the TCP and TLS handshakes, so
//! network noise never swamps a difference of a few ms. A request the recording
//! lacks gets a 404.

pub(crate) mod archive;
pub(crate) mod record;

use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, bail};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use self::archive::Archive;

/// The round trip added to each request by default, in ms.
pub(crate) const DEFAULT_RTT_MS: u64 = 50;

/// Requests the recording lacked, for the log.
static MISSES: AtomicUsize = AtomicUsize::new(0);

/// Every request so far, until taken.
static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

/// One request a browser sent the site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    /// Its full address.
    pub(crate) url: String,
    /// Whether it was a prefetch: `Sec-Purpose: prefetch`.
    pub(crate) prefetch: bool,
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

/// Requests the recording lacked so far.
pub(crate) fn misses() -> usize {
    MISSES.load(Ordering::Relaxed)
}

/// Starts replaying the recording in `dir`, adding `rtt_ms` to each request,
/// until the process exits.
pub(crate) fn serve(dir: &Path, rtt_ms: u64) -> anyhow::Result<Server> {
    let archive = Arc::new(Archive::read(dir)?);
    let bodies = Arc::new(dir.join("bodies"));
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
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").context("binding the replay")?;
    let port = listener.local_addr()?.port();
    let rtt = Duration::from_millis(rtt_ms);
    tracing::info!(port, responses = archive.len(), rtt_ms, "replaying");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (archive, bodies, config) = (
                Arc::clone(&archive),
                Arc::clone(&bodies),
                Arc::clone(&config),
            );
            std::thread::spawn(move || {
                let replay = Replay {
                    archive: &archive,
                    bodies: &bodies,
                    rtt,
                };
                if let Err(error) = replay.connection(stream, config) {
                    tracing::trace!(%error, "replay connection ended");
                }
            });
        }
    });
    Ok(Server { port, spki })
}

/// One connection's view of the replay.
struct Replay<'a> {
    archive: &'a Archive,
    bodies: &'a Path,
    rtt: Duration,
}

impl Replay<'_> {
    /// Serves one proxy connection: a tunnel to an `https` site, or plain
    /// requests by full address.
    fn connection(
        &self,
        stream: TcpStream,
        config: Arc<rustls::ServerConfig>,
    ) -> anyhow::Result<()> {
        stream.set_nodelay(true)?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let Some(head) = read_head(&mut reader)? else {
            return Ok(());
        };
        let (method, target) = request_line(&head)?;
        if method == "CONNECT" {
            let host = target
                .rsplit_once(':')
                .map_or(target, |(h, _)| h)
                .to_owned();
            // The TCP handshake with the site.
            std::thread::sleep(self.rtt);
            let mut stream = stream;
            stream.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
            // The TLS handshake.
            std::thread::sleep(self.rtt);
            let tls = rustls::StreamOwned::new(rustls::ServerConnection::new(config)?, stream);
            let mut tls = BufReader::new(tls);
            while let Some(head) = read_head(&mut tls)? {
                self.answer(&head, &mut tls, Some(&host))?;
            }
            return Ok(());
        }
        // Plain http, by full address, on a connection of its own.
        std::thread::sleep(self.rtt);
        let mut head = Some(head);
        while let Some(h) = head {
            self.answer(&h, &mut reader, None)?;
            head = read_head(&mut reader)?;
        }
        Ok(())
    }

    /// Answers one request from the recording, after a round trip.
    fn answer<S: Read + Write>(
        &self,
        head: &str,
        stream: &mut BufReader<S>,
        https_host: Option<&str>,
    ) -> anyhow::Result<()> {
        let (method, target) = request_line(head)?;
        // Skip a request body.
        let length = header(head, "content-length")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        std::io::copy(&mut stream.by_ref().take(length), &mut std::io::sink())?;
        let url = match https_host {
            Some(host) => format!("https://{host}{target}"),
            None => target.to_owned(),
        };
        let purpose = header(head, "sec-purpose");
        tracing::trace!(url, purpose, "request");
        if let Ok(mut log) = REQUESTS.lock() {
            log.push(Request {
                url: url.clone(),
                prefetch: loads_ahead(purpose, header(head, "sec-fetch-dest")),
            });
        }
        std::thread::sleep(self.rtt);
        let found = self
            .archive
            .find(&url)
            .filter(|_| method == "GET" || method == "HEAD");
        let mut response = Vec::new();
        match found {
            Some(entry) => {
                let body = match &entry.body {
                    Some(file) => std::fs::read(self.bodies.join(file)).unwrap_or_default(),
                    None => Vec::new(),
                };
                write!(response, "HTTP/1.1 {} OK\r\n", entry.status)?;
                for (name, value) in &entry.headers {
                    for line in value.lines() {
                        write!(response, "{name}: {line}\r\n")?;
                    }
                }
                write!(response, "Content-Length: {}\r\n\r\n", body.len())?;
                if method != "HEAD" {
                    response.extend_from_slice(&body);
                }
            }
            None => {
                let missed = MISSES.fetch_add(1, Ordering::Relaxed) + 1;
                tracing::debug!(url, missed, "not in the recording");
                if https_host.is_none() && method == "GET" {
                    // A site's http address sends it to https, as live sites do.
                    let to = url.replacen("http://", "https://", 1);
                    write!(
                        response,
                        "HTTP/1.1 301 Moved\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"
                    )?;
                } else {
                    response
                        .extend_from_slice(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                }
            }
        }
        let stream = stream.get_mut();
        stream.write_all(&response)?;
        stream.flush()?;
        Ok(())
    }
}

/// Reads a request's head, up to its blank line. `None` at the end of the
/// connection.
fn read_head<R: std::io::BufRead>(reader: &mut R) -> anyhow::Result<Option<String>> {
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        if line == "\r\n" || line == "\n" {
            if head.is_empty() {
                continue;
            }
            return Ok(Some(head));
        }
        head.push_str(&line);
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

/// A header's value in a request head.
/// Whether a request loads a page ahead: a prefetch, or the document of a
/// prerender. A prerendered page's own subresources say `prefetch;prerender`
/// too, but they are part of that one page.
fn loads_ahead(purpose: Option<&str>, dest: Option<&str>) -> bool {
    let Some(purpose) = purpose else {
        return false;
    };
    purpose.contains("prefetch") && (!purpose.contains("prerender") || dest == Some("document"))
}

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
        let mut input =
            "\r\nGET /a?b HTTP/1.1\r\nHost: x.org\r\nContent-Length: 3\r\n\r\nabc".as_bytes();
        let head = read_head(&mut input)?.context("no head")?;
        assert_eq!(request_line(&head)?, ("GET", "/a?b"));
        assert_eq!(header(&head, "content-length"), Some("3"));
        assert_eq!(header(&head, "host"), Some("x.org"));
        assert!(read_head(&mut "".as_bytes())?.is_none());
        Ok(())
    }

    #[test]
    fn replays_a_recorded_response_with_its_round_trip() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir_all(dir.path().join("bodies"))?;
        std::fs::write(dir.path().join("bodies/0"), "hello")?;
        let archive = Archive::new(vec![archive::Entry {
            url: "http://a.org/x".into(),
            status: 200,
            headers: vec![("content-type".into(), "text/plain".into())],
            body: Some("0".into()),
        }]);
        let replay = Replay {
            archive: &archive,
            bodies: &dir.path().join("bodies"),
            rtt: Duration::from_millis(5),
        };
        let mut stream = BufReader::new(std::io::Cursor::new(Vec::new()));
        let started = std::time::Instant::now();
        replay.answer("GET http://a.org/x?t=1 HTTP/1.1\r\n", &mut stream, None)?;
        assert!(started.elapsed() >= Duration::from_millis(5));
        let text = String::from_utf8(stream.into_inner().into_inner())?;
        assert!(text.starts_with("HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\n"));
        assert!(text.ends_with("Content-Length: 5\r\n\r\nhello"));
        let mut stream = BufReader::new(std::io::Cursor::new(Vec::new()));
        replay.answer("GET http://b.org/ HTTP/1.1\r\n", &mut stream, None)?;
        let text = String::from_utf8(stream.into_inner().into_inner())?;
        assert!(text.contains("Location: https://b.org/"));
        Ok(())
    }
}
