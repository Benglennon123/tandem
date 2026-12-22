//! Serves the fixture pages in `bench/fixtures/` on a local port, so the quick
//! benchmarks load the same bytes every run and need no network.
//!
//! Pages go by `*.localhost` names, such as `news.localhost`. Browsers send every
//! such name to the loopback address, and each is a site of its own, so pages get
//! their own renderers as real sites do.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context as _;

/// Whether pages are served storable, `Cache-Control: no-cache`, rather than
/// `no-store`. See [`set_cacheable`].
static CACHEABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Serves pages with `Cache-Control: no-cache` instead of `no-store`, for every
/// browser alike. A browser still asks for each page again, but may keep it, as
/// it may most real pages. tandem keeps no picture of a `no-store` page (ADR
/// 0061), so a benchmark of pictures or of unloading behind them needs this.
pub fn set_cacheable(on: bool) {
    CACHEABLE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The placeholder for the server's port in a pages file.
pub const PORT: &str = "{port}";

/// What pages reported at `/__viewport`: their width and height in CSS pixels.
/// Each browser's own chrome takes some of the window, so the benchmark records
/// how much each one leaves to the page.
static VIEWPORTS: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

/// What a page told the benchmark, besides its viewport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageReport {
    /// The page became `visible` or `hidden`, as `document.visibilityState` says.
    Visibility {
        /// The page's host, such as `news.localhost:8080`.
        host: String,
        /// `visible` or `hidden`.
        state: String,
    },
    /// The frame rate a smoothly scrolling page drew over its last 10 s.
    Frames {
        /// The page's host.
        host: String,
        /// Frames per second.
        fps: u32,
    },
    /// One phase of the scroll probe's frames, for `tandem-scrollbench`.
    Scroll {
        /// The page's host.
        host: String,
        /// `idle`, `script`, `smooth` or `done`.
        phase: String,
        /// The frames as the probe sends them: hundredths of a millisecond since
        /// the frame before, comma separated, negative where the page stood still.
        frames: String,
    },
}

/// Reports from pages since the last [`take_reports`].
static REPORTS: Mutex<Vec<PageReport>> = Mutex::new(Vec::new());

/// The reports pages sent since the last call, in order, emptying the list.
pub fn take_reports() -> Vec<PageReport> {
    REPORTS
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default()
}

/// The report in a `/__visible?state=..`, `/__frames?fps=..` or
/// `/__scroll?phase=..&f=..` request.
fn page_report(path: &str, host: &str) -> Option<PageReport> {
    let host = host.to_owned();
    if let Some(query) = path.strip_prefix("/__visible?") {
        let state = query_value(query, "state")?.to_owned();
        return Some(PageReport::Visibility { host, state });
    }
    if let Some(query) = path.strip_prefix("/__scroll?") {
        let phase = query_value(query, "phase")?.to_owned();
        let frames = query_value(query, "f").unwrap_or_default().to_owned();
        return Some(PageReport::Scroll {
            host,
            phase,
            frames,
        });
    }
    let query = path.strip_prefix("/__frames?")?;
    let fps = query_value(query, "fps")?.parse().ok()?;
    Some(PageReport::Frames { host, fps })
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == key))
        .map(|(_, v)| v)
}

/// The viewports reported since the last call, emptying the list.
pub fn take_viewports() -> Vec<(u32, u32)> {
    VIEWPORTS
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default()
}

/// The width and height in a `/__viewport?w=..&h=..` request.
fn viewport(path: &str) -> Option<(u32, u32)> {
    let query = path.strip_prefix("/__viewport?")?;
    let mut w = None;
    let mut h = None;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("w", v)) => w = v.parse().ok(),
            Some(("h", v)) => h = v.parse().ok(),
            _ => {}
        }
    }
    Some((w?, h?))
}

/// The fixture pages directory.
pub fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/fixtures")
}

/// Serves `root` on a free port, on IPv4 and IPv6 loopback, until the process
/// exits. Returns the port.
pub fn serve(root: PathBuf) -> anyhow::Result<u16> {
    let v4 = TcpListener::bind("127.0.0.1:0").context("binding the fixture server")?;
    let port = v4.local_addr()?.port();
    let mut listeners = vec![v4];
    // Browsers may try `::1` first for a `.localhost` name.
    match TcpListener::bind(("::1", port)) {
        Ok(v6) => listeners.push(v6),
        Err(error) => tracing::warn!(%error, port, "fixtures not served on ::1"),
    }
    for listener in listeners {
        let root = root.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let root = root.clone();
                std::thread::spawn(move || {
                    if let Err(error) = respond(&root, stream) {
                        tracing::debug!(%error, "fixture request failed");
                    }
                });
            }
        });
    }
    Ok(port)
}

fn respond(root: &Path, mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    // Read the headers to their end, so the browser sees a clean close.
    let mut host = String::new();
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("host")
        {
            value.trim().clone_into(&mut host);
        }
        line.clear();
    }
    let path = request.split_whitespace().nth(1).unwrap_or("/");
    if let Some(report) = page_report(path, &host) {
        if let Ok(mut all) = REPORTS.lock() {
            all.push(report);
        }
        return stream.write_all(
            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    if let Some(size) = viewport(path) {
        if let Ok(mut all) = VIEWPORTS.lock() {
            all.push(size);
        }
        return stream.write_all(
            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    if let Some(picture) = crate::pictures::requested(path) {
        // Storable, as pictures on real pages are.
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/bmp\r\nContent-Length: {}\r\nCache-Control: max-age=3600\r\nConnection: close\r\n\r\n",
            picture.len()
        );
        stream.write_all(head.as_bytes())?;
        return stream.write_all(&picture);
    }
    match resolve(root, path).and_then(|file| Some((std::fs::read(&file).ok()?, file))) {
        Some((body, file)) => {
            let cache = if CACHEABLE.load(std::sync::atomic::Ordering::Relaxed) {
                "no-cache"
            } else {
                "no-store"
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\nConnection: close\r\n\r\n",
                content_type(&file),
                body.len()
            );
            stream.write_all(head.as_bytes())?;
            stream.write_all(&body)
        }
        None => stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
    }
}

/// The file under `root` a request path names, without its query. `None` for a
/// path that would leave `root`.
fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let path = path.split(['?', '#']).next()?.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let relative = Path::new(path);
    if !relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    Some(root.join(relative))
}

fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

/// Whether pages need the fixture server.
pub fn uses_fixtures(pages: &[String]) -> bool {
    pages.iter().any(|p| p.contains(PORT))
}

/// `pages` with `{port}` filled in.
pub fn with_port(pages: &[String], port: u16) -> Vec<String> {
    pages
        .iter()
        .map(|p| p.replace(PORT, &port.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn paths_stay_inside_the_root() {
        let root = Path::new("/f");
        assert_eq!(resolve(root, "/news.html?x=1"), Some("/f/news.html".into()));
        assert_eq!(resolve(root, "/"), Some("/f/index.html".into()));
        assert_eq!(resolve(root, "/../secret"), None);
        assert_eq!(resolve(root, "/a/./b"), Some("/f/a/b".into()));
    }

    #[test]
    fn viewports_read_width_and_height() {
        assert_eq!(viewport("/__viewport?w=1280&h=740"), Some((1280, 740)));
        assert_eq!(viewport("/__viewport?h=7&w=9&x=1"), Some((9, 7)));
        assert_eq!(viewport("/__viewport?w=1"), None);
        assert_eq!(viewport("/a.html?w=1&h=2"), None);
    }

    #[test]
    fn pages_report_visibility_and_frames() {
        assert_eq!(
            page_report("/__visible?state=hidden", "a.localhost:1"),
            Some(PageReport::Visibility {
                host: "a.localhost:1".into(),
                state: "hidden".into()
            })
        );
        assert_eq!(
            page_report("/__frames?fps=118", "b"),
            Some(PageReport::Frames {
                host: "b".into(),
                fps: 118
            })
        );
        assert_eq!(page_report("/__frames?fps=x", "b"), None);
        assert_eq!(
            page_report("/__scroll?phase=smooth&dpr=2&f=833,-834", "c"),
            Some(PageReport::Scroll {
                host: "c".into(),
                phase: "smooth".into(),
                frames: "833,-834".into()
            })
        );
        assert_eq!(page_report("/a.html?state=visible", "b"), None);
    }

    #[test]
    fn types_follow_the_extension() {
        assert_eq!(
            content_type(Path::new("a.html")),
            "text/html; charset=utf-8"
        );
        assert_eq!(content_type(Path::new("a.js")), "text/javascript");
    }

    #[test]
    fn every_listed_fixture_page_exists() -> anyhow::Result<()> {
        let mut pages = Vec::new();
        for list in ["pages.txt", "session.txt", "scroll.txt"] {
            pages.extend(crate::pages::read_pages(&dir().join(list))?);
        }
        assert!(pages.len() >= 66);
        for page in pages {
            let path = page
                .split(PORT)
                .nth(1)
                .context("no port in a fixture page")?;
            let file = resolve(&dir(), path).context("bad fixture path")?;
            assert!(file.is_file(), "{} is missing", file.display());
        }
        Ok(())
    }

    #[test]
    fn serves_a_file_over_http() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("a.html"), "<p>hi</p>")?;
        let port = serve(root.path().to_path_buf())?;
        let mut stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.write_all(b"GET /a.html HTTP/1.1\r\nHost: x.localhost\r\n\r\n")?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(response.ends_with("<p>hi</p>"));
        let mut stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.write_all(b"GET /nope HTTP/1.1\r\n\r\n")?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        assert!(response.starts_with("HTTP/1.1 404"));
        Ok(())
    }
}
