//! The replay's network side, on its own tokio runtime: the proxy's `CONNECT`
//! tunnels, TLS, and HTTP/1.1 or HTTP/2 inside them, each answer sent when
//! [`answer`] says. Plain `http` requests by full address too.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, bail};
use bytes::Bytes;
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWrite,
    AsyncWriteExt as _, BufReader,
};
use tokio::net::TcpStream;
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep, sleep_until};

use super::answer::{Answer, answer, preflight};
use super::archive::{Archive, body_key};
use super::{Pace, header, note, request_line};

/// Every connection still open, to close them all between visits.
static OPEN: Mutex<Vec<AbortHandle>> = Mutex::new(Vec::new());

/// What every connection shares.
pub(super) struct Shared {
    /// The recording.
    pub(super) archive: Archive,
    /// Where its bodies are.
    pub(super) bodies: PathBuf,
    /// TLS, offering HTTP/2 when the pace allows.
    pub(super) tls: Arc<rustls::ServerConfig>,
    /// How answers are paced.
    pub(super) pace: Pace,
}

/// Serves `listener` on a runtime of its own until the process exits.
pub(super) fn spawn(listener: TcpListener, shared: Shared) -> anyhow::Result<()> {
    listener.set_nonblocking(true)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .context("starting the replay's runtime")?;
    let shared = Arc::new(shared);
    std::thread::spawn(move || {
        runtime.block_on(async move {
            let listener = match tokio::net::TcpListener::from_std(listener) {
                Ok(l) => l,
                Err(error) => {
                    tracing::error!(%error, "the replay could not listen");
                    return;
                }
            };
            while let Ok((stream, _)) = listener.accept().await {
                let shared = Arc::clone(&shared);
                let task = tokio::spawn(async move {
                    if let Err(error) = connection(stream, shared).await {
                        tracing::trace!(error = %format!("{error:#}"), "replay connection ended");
                    }
                });
                if let Ok(mut open) = OPEN.lock() {
                    open.retain(|t| !t.is_finished());
                    open.push(task.abort_handle());
                }
            }
        });
    });
    Ok(())
}

/// Closes every open connection.
pub(super) fn drop_connections() {
    if let Ok(mut open) = OPEN.lock() {
        for task in open.drain(..) {
            task.abort();
        }
    }
}

/// Serves one proxy connection: a tunnel to an `https` site, or plain
/// requests by full address.
async fn connection(stream: TcpStream, shared: Arc<Shared>) -> anyhow::Result<()> {
    stream.set_nodelay(true)?;
    let mut reader = BufReader::new(stream);
    let Some(head) = read_head(&mut reader).await? else {
        return Ok(());
    };
    let (method, target) = request_line(&head)?;
    if method != "CONNECT" {
        // Plain http, by full address, on a connection of its own.
        sleep(shared.pace.rtt()).await;
        let mut head = Some(head);
        while let Some(h) = head {
            http1(&h, &mut reader, &shared, None).await?;
            head = read_head(&mut reader).await?;
        }
        return Ok(());
    }
    let host = target.to_owned();
    // The TCP handshake, then the TLS one.
    let handshake = match shared.pace {
        Pace::Recorded { .. } => shared.archive.connect_ms(&host),
        Pace::Fixed { .. } => None,
    }
    .map_or(shared.pace.rtt() * 2, |ms| {
        Duration::from_secs_f64(ms / 1000.0)
    });
    sleep(handshake / 2).await;
    if !reader.buffer().is_empty() {
        bail!("the client spoke before the tunnel opened");
    }
    let mut stream = reader.into_inner();
    stream
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    sleep(handshake / 2).await;
    let tls = tokio_rustls::TlsAcceptor::from(Arc::clone(&shared.tls))
        .accept(stream)
        .await?;
    let host = host
        .rsplit_once(':')
        .map_or(host.as_str(), |(h, _)| h)
        .to_owned();
    if tls.get_ref().1.alpn_protocol() == Some(b"h2") {
        return http2(tls, Arc::clone(&shared), host).await;
    }
    let mut tls = BufReader::new(tls);
    while let Some(head) = read_head(&mut tls).await? {
        http1(&head, &mut tls, &shared, Some(&host)).await?;
    }
    Ok(())
}

/// Reads a request's head, up to its blank line. `None` at the end of the
/// connection.
async fn read_head<R: AsyncBufRead + Unpin>(reader: &mut R) -> anyhow::Result<Option<String>> {
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await? == 0 {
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

/// Answers one HTTP/1.1 request, through a tunnel to `https_host` or by full
/// address.
async fn http1<S: AsyncRead + AsyncWrite + Unpin>(
    head: &str,
    stream: &mut BufReader<S>,
    shared: &Shared,
    https_host: Option<&str>,
) -> anyhow::Result<()> {
    let started = Instant::now();
    let (method, target) = request_line(head)?;
    let length = header(head, "content-length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let mut body = Vec::new();
    (&mut *stream).take(length).read_to_end(&mut body).await?;
    let url = match https_host {
        Some(host) => format!("https://{host}{target}"),
        None => target.to_owned(),
    };
    let answer = respond_to(shared, method, &url, &body, https_host.is_some(), head);
    sleep_until(started + answer.wait).await;
    let mut out = Vec::new();
    out.extend_from_slice(format!("HTTP/1.1 {} OK\r\n", answer.status).as_bytes());
    for (name, value) in &answer.headers {
        for line in value.lines() {
            out.extend_from_slice(format!("{name}: {line}\r\n").as_bytes());
        }
    }
    let length = if method == "HEAD" {
        // A HEAD says the GET's length, but sends no body.
        shared
            .archive
            .find("GET", &url, None)
            .and_then(|e| e.body.as_ref())
            .and_then(|f| std::fs::metadata(shared.bodies.join(f)).ok())
            .map_or(0, |m| m.len())
    } else {
        answer.body.len() as u64
    };
    out.extend_from_slice(format!("Content-Length: {length}\r\n\r\n").as_bytes());
    let stream = stream.get_mut();
    stream.write_all(&out).await?;
    let first = Instant::now();
    let mut sent = 0;
    for (end, at) in pieces(&answer) {
        sleep_until(first + at).await;
        stream.write_all(&answer.body[sent..end]).await?;
        sent = end;
    }
    stream.flush().await?;
    Ok(())
}

/// The body's pieces, or the whole body at once.
fn pieces(answer: &Answer) -> Vec<(usize, Duration)> {
    if answer.pieces.is_empty() && !answer.body.is_empty() {
        vec![(answer.body.len(), Duration::ZERO)]
    } else {
        answer.pieces.clone()
    }
}

/// Looks the request up, and notes it.
fn respond_to(
    shared: &Shared,
    method: &str,
    url: &str,
    body: &[u8],
    https: bool,
    head: &str,
) -> Answer {
    let page = header(head, "sec-fetch-mode").is_some();
    if method == "OPTIONS" {
        note(url, None, None, false, page);
        return preflight(
            shared.pace,
            header(head, "origin"),
            header(head, "access-control-request-method"),
            header(head, "access-control-request-headers"),
        );
    }
    let key = (method == "POST").then(|| body_key(body));
    let answer = answer(
        &shared.archive,
        &shared.bodies,
        shared.pace,
        method,
        url,
        key,
        https,
    );
    note(
        url,
        header(head, "sec-purpose"),
        header(head, "sec-fetch-dest"),
        answer.missed,
        page,
    );
    answer
}

/// Serves HTTP/2 on a tunnel to `host`, each stream on a task of its own.
async fn http2<S>(stream: S, shared: Arc<Shared>, host: String) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut connection = h2::server::Builder::new()
        .max_concurrent_streams(1000)
        .initial_window_size(16 << 20)
        .initial_connection_window_size(64 << 20)
        .handshake::<_, Bytes>(stream)
        .await?;
    while let Some(next) = connection.accept().await {
        let (request, respond) = next?;
        let (shared, host) = (Arc::clone(&shared), host.clone());
        tokio::spawn(async move {
            if let Err(error) = h2_stream(request, respond, &shared, &host).await {
                tracing::trace!(%error, "replay stream ended");
            }
        });
    }
    Ok(())
}

/// Answers one HTTP/2 stream.
async fn h2_stream(
    request: http::Request<h2::RecvStream>,
    mut respond: h2::server::SendResponse<Bytes>,
    shared: &Shared,
    host: &str,
) -> anyhow::Result<()> {
    let started = Instant::now();
    let (parts, mut incoming) = request.into_parts();
    let mut body = Vec::new();
    while let Some(data) = incoming.data().await {
        let data = data?;
        let _ = incoming.flow_control().release_capacity(data.len());
        body.extend_from_slice(&data);
    }
    let method = parts.method.as_str();
    let authority = parts.uri.authority().map_or(host, |a| a.host());
    let path = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let url = format!("https://{authority}{path}");
    // The headers as an HTTP/1.1 head, for the purpose and destination.
    let mut head = format!("{method} {path} HTTP/2\r\n");
    for (name, value) in &parts.headers {
        if let Ok(value) = value.to_str() {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    let answer = respond_to(shared, method, &url, &body, true, &head);
    sleep_until(started + answer.wait).await;
    let mut response = http::Response::builder().status(answer.status);
    for (name, value) in &answer.headers {
        for line in value.lines() {
            response = response.header(name.as_str(), line);
        }
    }
    let response = response
        .header("content-length", answer.body.len())
        .body(())
        .or_else(|_| {
            // A recorded header h2 refuses: answer without the headers.
            http::Response::builder()
                .status(answer.status)
                .header("content-length", answer.body.len())
                .body(())
        })?;
    let mut send = respond.send_response(response, answer.body.is_empty())?;
    let first = Instant::now();
    let mut sent = 0;
    let all = pieces(&answer);
    for (i, (end, at)) in all.iter().enumerate() {
        sleep_until(first + *at).await;
        let piece = Bytes::copy_from_slice(&answer.body[sent..*end]);
        send.send_data(piece, i + 1 == all.len())?;
        sent = *end;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn heads_end_at_their_blank_line() -> anyhow::Result<()> {
        let mut input = "\r\nGET /a HTTP/1.1\r\nHost: x.org\r\n\r\nabc".as_bytes();
        let head = read_head(&mut input).await?.context("no head")?;
        assert_eq!(head, "GET /a HTTP/1.1\r\nHost: x.org\r\n");
        assert!(read_head(&mut "".as_bytes()).await?.is_none());
        Ok(())
    }
}
