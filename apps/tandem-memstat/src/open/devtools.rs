//! Opens tabs in a Chromium browser through the DevTools HTTP endpoints. These
//! need no DevTools session, so no page has a debugger attached.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::time::Duration;

use anyhow::{Context as _, bail};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Target {
    id: String,
    #[serde(rename = "type")]
    kind: String,
}

/// Ok once the browser lists its first page.
pub(super) fn ready(port: u16) -> anyhow::Result<()> {
    let targets: Vec<Target> =
        serde_json::from_str(&request(port, "GET", "/json/list")?).context("reading targets")?;
    if !targets.iter().any(|t| t.kind == "page") {
        bail!("no page yet");
    }
    Ok(())
}

/// Opens `url` in a new tab and brings it to the front.
pub(super) fn open(port: u16, url: &str) -> anyhow::Result<()> {
    let target: Target = serde_json::from_str(&request(port, "PUT", &format!("/json/new?{url}"))?)
        .context("reading the new tab")?;
    request(port, "GET", &format!("/json/activate/{}", target.id))?;
    Ok(())
}

/// Minimizes the window of the browser's first page, as a person sends the
/// browser to the Dock. Uses the browser's own DevTools session, which attaches
/// to no page.
pub(super) fn minimize(port: u16) -> anyhow::Result<()> {
    let targets: Vec<Target> =
        serde_json::from_str(&request(port, "GET", "/json/list")?).context("reading targets")?;
    let page = targets
        .iter()
        .find(|t| t.kind == "page")
        .context("no page to minimize")?;
    let version: Version =
        serde_json::from_str(&request(port, "GET", "/json/version")?).context("reading version")?;
    let path = browser_path(&version.socket).context("no browser socket")?;
    let mut socket = super::ws::Socket::connect(port, path)?;
    let window = call(
        &mut socket,
        1,
        "Browser.getWindowForTarget",
        serde_json::json!({ "targetId": page.id }),
    )?;
    let window_id = window["windowId"].as_i64().context("no window id")?;
    call(
        &mut socket,
        2,
        "Browser.setWindowBounds",
        serde_json::json!({ "windowId": window_id, "bounds": { "windowState": "minimized" } }),
    )?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct Version {
    #[serde(rename = "webSocketDebuggerUrl")]
    socket: String,
}

/// The path of `ws://127.0.0.1:9222/devtools/browser/<id>`.
fn browser_path(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("ws://")?;
    rest.find('/').map(|at| &rest[at..])
}

/// Sends one DevTools command and waits for its answer, skipping events.
fn call(
    socket: &mut super::ws::Socket,
    id: u64,
    method: &str,
    params: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let message = serde_json::json!({ "id": id, "method": method, "params": params });
    socket.send(&message.to_string())?;
    loop {
        let mut reply: serde_json::Value = serde_json::from_str(&socket.receive()?)?;
        if reply["id"].as_u64() != Some(id) {
            continue;
        }
        if let Some(error) = reply.get("error") {
            bail!("{method}: {error}");
        }
        return Ok(reply["result"].take());
    }
}

/// One request to the DevTools server, returning the body.
fn request(port: u16, method: &str, path: &str) -> anyhow::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).context("connecting to devtools")?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )?;
    // Chrome keeps the connection open whatever the request asks, so read the
    // head, then as many bytes as it says the body has.
    let mut response = Vec::new();
    let mut chunk = [0u8; 8192];
    let body_at = loop {
        if let Some(at) = response.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = stream.read(&mut chunk).context("reading devtools")?;
        if n == 0 {
            bail!("devtools closed before the head");
        }
        response.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&response[..body_at]).into_owned();
    super::expect_ok(&head, path)?;
    let length = content_length(&head).context("no content length")?;
    while response.len() < body_at + length {
        let n = stream.read(&mut chunk).context("reading devtools")?;
        if n == 0 {
            bail!("devtools closed mid body");
        }
        response.extend_from_slice(&chunk[..n]);
    }
    Ok(String::from_utf8_lossy(&response[body_at..body_at + length]).into_owned())
}

/// The `Content-Length` a response head gives.
fn content_length(head: &str) -> Option<usize> {
    head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse().ok())?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_read_their_kind() -> anyhow::Result<()> {
        let json = r#"[{"id":"a","type":"page","url":"x"},{"id":"b","type":"service_worker"}]"#;
        let targets: Vec<Target> = serde_json::from_str(json)?;
        assert_eq!(targets.iter().filter(|t| t.kind == "page").count(), 1);
        Ok(())
    }

    #[test]
    fn the_browser_socket_path_drops_the_host() {
        assert_eq!(
            browser_path("ws://127.0.0.1:9222/devtools/browser/ab-cd"),
            Some("/devtools/browser/ab-cd")
        );
        assert_eq!(browser_path("http://x/y"), None);
    }

    #[test]
    fn content_length_reads_chrome_heads() {
        let head = "HTTP/1.1 200 OK\r\nContent-Length:457\r\nContent-Type:application/json\r\n\r\n";
        assert_eq!(content_length(head), Some(457));
        assert_eq!(content_length("HTTP/1.1 200 OK\r\n\r\n"), None);
    }
}
