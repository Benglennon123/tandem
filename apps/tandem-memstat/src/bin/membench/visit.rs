//! Brings each tab of a Chromium browser to the front once, through the DevTools
//! HTTP endpoints, so every page is on screen for a while as tandem's are.
//!
//! Chrome loads background tabs without showing them, so it never paints them.
//! tandem shows each tab given at launch. Without this step the two would do
//! different work.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::Deserialize;

/// How long to wait for every page target to appear.
const TARGETS_WAIT: Duration = Duration::from_secs(30);

/// A free local port for `--remote-debugging-port`.
pub(crate) fn free_port() -> anyhow::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("finding a free port")?;
    Ok(listener.local_addr()?.port())
}

#[derive(Debug, Deserialize)]
struct Target {
    id: String,
    #[serde(rename = "type")]
    kind: String,
}

/// Waits for `pages` page targets on `port`, then activates each for `dwell`.
pub(crate) fn chromium(port: u16, pages: usize, dwell: Duration) -> anyhow::Result<()> {
    let deadline = Instant::now() + TARGETS_WAIT;
    let ids = loop {
        let ids = page_ids(port).unwrap_or_default();
        if ids.len() >= pages {
            break ids;
        }
        if Instant::now() >= deadline {
            bail!("only {} of {pages} tabs appeared", ids.len());
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    for id in ids {
        get(port, &format!("/json/activate/{id}"))?;
        std::thread::sleep(dwell);
    }
    Ok(())
}

fn page_ids(port: u16) -> anyhow::Result<Vec<String>> {
    let body = get(port, "/json/list")?;
    let targets: Vec<Target> = serde_json::from_str(&body).context("reading targets")?;
    Ok(parse_ids(targets))
}

fn parse_ids(targets: Vec<Target>) -> Vec<String> {
    targets
        .into_iter()
        .filter(|t| t.kind == "page")
        .map(|t| t.id)
        .collect()
}

/// A GET to the DevTools server, returning the body.
fn get(port: u16, path: &str) -> anyhow::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).context("connecting to devtools")?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (head, body) = response.split_once("\r\n\r\n").context("no http body")?;
    if !head.starts_with("HTTP/1.1 200") {
        bail!("{path}: {}", head.lines().next().unwrap_or(""));
    }
    Ok(body.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_are_visited() -> anyhow::Result<()> {
        let json = r#"[{"id":"a","type":"page"},{"id":"b","type":"service_worker"},
                       {"id":"c","type":"page","url":"https://x"}]"#;
        let targets: Vec<Target> = serde_json::from_str(json)?;
        assert_eq!(parse_ids(targets), ["a", "c"]);
        Ok(())
    }
}
