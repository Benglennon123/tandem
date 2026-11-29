//! Serves the fixture pages in `bench/fixtures/` on a local port, so the quick
//! benchmark loads the same bytes every run and needs no network.
//!
//! Pages go by `*.localhost` names, such as `news.localhost`. Browsers send every
//! such name to the loopback address, and each is a site of its own, so pages get
//! their own renderers as real sites do.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};

use anyhow::Context as _;

/// The placeholder for the server's port in a pages file.
pub(crate) const PORT: &str = "{port}";

/// The fixture pages directory.
pub(crate) fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/fixtures")
}

/// Serves `root` on a free port, on IPv4 and IPv6 loopback, until the process
/// exits. Returns the port.
pub(crate) fn serve(root: PathBuf) -> anyhow::Result<u16> {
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
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }
    let path = request.split_whitespace().nth(1).unwrap_or("/");
    match resolve(root, path).and_then(|file| Some((std::fs::read(&file).ok()?, file))) {
        Some((body, file)) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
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
    fn types_follow_the_extension() {
        assert_eq!(
            content_type(Path::new("a.html")),
            "text/html; charset=utf-8"
        );
        assert_eq!(content_type(Path::new("a.js")), "text/javascript");
    }

    #[test]
    fn every_listed_fixture_page_exists() -> anyhow::Result<()> {
        let pages = std::fs::read_to_string(dir().join("pages.txt"))?;
        let pages = crate::args::parse_pages(&pages);
        assert!(pages.len() >= 5);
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
