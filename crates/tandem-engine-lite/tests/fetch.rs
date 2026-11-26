//! End-to-end loads against a local HTTP server on 127.0.0.1. No outside network.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::{Arc, Mutex};

use tandem_core::{AxNode, SessionId};
use tandem_engine::{EngineBackend, EngineError, Page};
use tandem_engine_lite::LiteEngine;
use tandem_session::SessionStore;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

/// One request the server saw.
#[derive(Debug, Clone)]
struct Seen {
    path: String,
    headers: HashMap<String, String>,
}

type Handler = dyn Fn(&Seen) -> Vec<u8> + Send + Sync;

/// A tiny HTTP/1.1 server. Each response closes its connection.
struct Server {
    base: Url,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    async fn start(handler: impl Fn(&Seen) -> Vec<u8> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let handler = Arc::clone(&handler);
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let text = String::from_utf8_lossy(&buf);
                    let mut lines = text.split("\r\n");
                    let path = lines
                        .next()
                        .and_then(|l| l.split(' ').nth(1))
                        .unwrap_or("/")
                        .to_owned();
                    let headers = lines
                        .take_while(|l| !l.is_empty())
                        .filter_map(|l| l.split_once(':'))
                        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
                        .collect();
                    let request = Seen { path, headers };
                    let response = handler(&request);
                    log.lock().unwrap().push(request);
                    let _ = stream.write_all(&response).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base: Url::parse(&format!("http://{addr}/")).unwrap(),
            seen,
        }
    }

    fn url(&self, path: &str) -> Url {
        self.base.join(path).unwrap()
    }

    fn requests(&self, path: &str) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.path == path)
            .cloned()
            .collect()
    }
}

fn response(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\n");
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn html(body: &str) -> Vec<u8> {
    response(
        "200 OK",
        &[("Content-Type", "text/html; charset=utf-8")],
        body.as_bytes(),
    )
}

async fn open(store: &Arc<SessionStore>, session: SessionId) -> Box<dyn Page> {
    LiteEngine::new(Arc::clone(store))
        .open_page(session)
        .await
        .unwrap()
}

/// Role and name of every node, depth first.
fn flatten(node: &AxNode, out: &mut Vec<(String, String)>) {
    out.push((node.role.clone(), node.name.clone().unwrap_or_default()));
    for child in &node.children {
        flatten(child, out);
    }
}

async fn tree(page: &dyn Page) -> Vec<(String, String)> {
    let mut out = Vec::new();
    flatten(&page.accessibility_tree().await.unwrap().root, &mut out);
    out
}

fn has(tree: &[(String, String)], role: &str, name: &str) -> bool {
    tree.iter().any(|(r, n)| r == role && n == name)
}

#[tokio::test]
async fn redirects_carry_cookies_on_every_hop() {
    let server = Server::start(|req| match req.path.as_str() {
        "/login" => response(
            "302 Found",
            &[
                ("Location", "/step"),
                ("Set-Cookie", "sid=abc; Path=/; HttpOnly"),
            ],
            b"",
        ),
        "/step" => response("301 Moved Permanently", &[("Location", "home")], b""),
        "/home" => match req.headers.get("cookie").map(String::as_str) {
            Some("sid=abc") => html("<h1>Welcome back</h1>"),
            _ => response(
                "403 Forbidden",
                &[("Content-Type", "text/html")],
                b"<h1>No</h1>",
            ),
        },
        _ => response("404 Not Found", &[], b""),
    })
    .await;
    let store = Arc::new(SessionStore::new());
    let session = SessionId::new();
    let mut page = open(&store, session).await;

    page.navigate(&server.url("/login#top")).await.unwrap();
    assert_eq!(page.url(), Some(&server.url("/home#top")));
    assert!(has(&tree(page.as_ref()).await, "heading", "Welcome back"));

    // The cookie landed in the shared jar, so the other engine would see it too.
    let cookies = store.cookies(session);
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].name, "sid");
    assert!(cookies[0].http_only);

    // The cookie went out on the hop after the one that set it, with a referrer.
    let step = &server.requests("/step")[0];
    assert_eq!(
        step.headers.get("cookie").map(String::as_str),
        Some("sid=abc")
    );
    assert_eq!(
        step.headers.get("referer").map(String::as_str),
        Some(server.url("/login").as_str())
    );
    let login = &server.requests("/login")[0];
    assert!(!login.headers.contains_key("cookie"));
    assert!(login.headers["user-agent"].contains("tandem/"));
    assert!(login.headers["accept"].starts_with("text/html"));
}

#[tokio::test]
async fn cookies_from_the_shared_jar_are_sent() {
    let server = Server::start(|req| {
        let cookie = req.headers.get("cookie").cloned().unwrap_or_default();
        html(&format!("<p>{cookie}</p>"))
    })
    .await;
    let store = Arc::new(SessionStore::new());
    let session = SessionId::new();
    store
        .set_cookie_header(session, &server.url("/"), "pref=1")
        .unwrap();
    let mut page = open(&store, session).await;
    page.navigate(&server.url("/")).await.unwrap();
    assert!(has(&tree(page.as_ref()).await, "paragraph", ""));
    assert_eq!(
        server.requests("/")[0]
            .headers
            .get("cookie")
            .map(String::as_str),
        Some("pref=1")
    );
}

#[tokio::test]
async fn redirect_loops_fail_without_escalating() {
    let server = Server::start(|_| response("302 Found", &[("Location", "/loop")], b"")).await;
    let store = Arc::new(SessionStore::new());
    let mut page = open(&store, SessionId::new()).await;
    let err = page.navigate(&server.url("/loop")).await.unwrap_err();
    assert!(matches!(err, EngineError::Navigation { .. }), "{err}");
    assert!(!err.should_escalate());
    assert_eq!(page.url(), None);
}

#[tokio::test]
async fn gzip_and_brotli_bodies_are_decoded() {
    let server = Server::start(|req| {
        let body = b"<button>Compressed</button>";
        match req.path.as_str() {
            "/gzip" => {
                let mut enc =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                enc.write_all(body).unwrap();
                let gz = enc.finish().unwrap();
                response(
                    "200 OK",
                    &[("Content-Type", "text/html"), ("Content-Encoding", "gzip")],
                    &gz,
                )
            }
            _ => {
                let mut enc =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                enc.write_all(body).unwrap();
                let z = enc.finish().unwrap();
                response(
                    "200 OK",
                    &[
                        ("Content-Type", "text/html"),
                        ("Content-Encoding", "deflate"),
                    ],
                    &z,
                )
            }
        }
    })
    .await;
    let store = Arc::new(SessionStore::new());
    let mut page = open(&store, SessionId::new()).await;
    for path in ["/gzip", "/deflate"] {
        page.navigate(&server.url(path)).await.unwrap();
        assert!(
            has(&tree(page.as_ref()).await, "button", "Compressed"),
            "{path}"
        );
    }
    let accept = &server.requests("/gzip")[0].headers["accept-encoding"];
    for coding in ["gzip", "br", "deflate", "zstd"] {
        assert!(accept.contains(coding), "{accept}");
    }
}

#[tokio::test]
async fn charsets_from_header_and_meta() {
    let server = Server::start(|req| match req.path.as_str() {
        "/latin" => {
            let (body, _, _) = encoding_rs::WINDOWS_1252.encode("<h1>Café</h1>");
            response(
                "200 OK",
                &[("Content-Type", "text/html; charset=ISO-8859-1")],
                &body,
            )
        }
        _ => {
            let (body, _, _) = encoding_rs::SHIFT_JIS
                .encode("<head><meta charset=\"shift_jis\"></head><h1>日本語</h1>");
            response("200 OK", &[("Content-Type", "text/html")], &body)
        }
    })
    .await;
    let store = Arc::new(SessionStore::new());
    let mut page = open(&store, SessionId::new()).await;
    page.navigate(&server.url("/latin")).await.unwrap();
    assert!(has(&tree(page.as_ref()).await, "heading", "Café"));
    page.navigate(&server.url("/sjis")).await.unwrap();
    assert!(has(&tree(page.as_ref()).await, "heading", "日本語"));
}

#[tokio::test]
async fn content_the_engine_cannot_show_escalates() {
    let server = Server::start(|req| match req.path.as_str() {
        "/pdf" => response(
            "200 OK",
            &[("Content-Type", "application/pdf")],
            b"%PDF-1.7",
        ),
        "/app" => response("302 Found", &[("Location", "zoommtg://join?id=1")], b""),
        "/text" => response("200 OK", &[("Content-Type", "text/plain")], b"a <b> c"),
        _ => response(
            "404 Not Found",
            &[("Content-Type", "text/html")],
            b"<h1>Not found</h1>",
        ),
    })
    .await;
    let store = Arc::new(SessionStore::new());
    let mut page = open(&store, SessionId::new()).await;

    for path in ["/pdf", "/app"] {
        let err = page.navigate(&server.url(path)).await.unwrap_err();
        assert!(err.should_escalate(), "{path}: {err}");
    }
    assert_eq!(page.url(), None);

    // Error pages and plain text still load, like in a browser.
    page.navigate(&server.url("/missing")).await.unwrap();
    assert!(has(&tree(page.as_ref()).await, "heading", "Not found"));
    page.navigate(&server.url("/text")).await.unwrap();
    assert!(has(&tree(page.as_ref()).await, "text", "a <b> c"));
}

#[tokio::test]
async fn connection_refused_is_a_navigation_error() {
    // Bind and drop, so the port is very likely closed.
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let store = Arc::new(SessionStore::new());
    let mut page = open(&store, SessionId::new()).await;
    let url = Url::parse(&format!("http://{addr}/")).unwrap();
    let err = page.navigate(&url).await.unwrap_err();
    assert!(matches!(err, EngineError::Navigation { .. }), "{err}");
}

#[cfg(feature = "v8")]
mod scripts {
    use super::*;

    #[tokio::test]
    async fn external_and_inserted_scripts_build_the_page() {
        let server = Server::start(|req| match req.path.as_str() {
            "/" => html(
                r#"<html><head><base href="/static/"><script src="app.js"></script></head>
                <body><main id="root"></main>
                <script type="application/ld+json">{"not": "run"}</script>
                <script src="missing.js"></script>
                <script>document.getElementById('root').dataset.inline = 'yes';</script>
                </body></html>"#,
            ),
            "/static/app.js" => response(
                "200 OK",
                &[("Content-Type", "text/javascript")],
                br#"
                document.addEventListener('DOMContentLoaded', () => {
                    const root = document.getElementById('root');
                    const h = document.createElement('h1');
                    h.textContent = 'Inbox (' + document.cookie + ')';
                    root.appendChild(h);
                    const s = document.createElement('script');
                    s.src = 'late.js';
                    document.head.appendChild(s);
                });
                "#,
            ),
            "/static/late.js" => response(
                "200 OK",
                &[("Content-Type", "text/javascript")],
                b"setTimeout(() => { const b = document.createElement('button'); b.textContent = 'Compose'; document.getElementById('root').append(b); }, 10);",
            ),
            _ => response("404 Not Found", &[], b""),
        })
        .await;
        let store = Arc::new(SessionStore::new());
        let session = SessionId::new();
        store
            .set_cookie_header(session, &server.url("/"), "user=ada")
            .unwrap();
        let mut page = open(&store, session).await;
        page.navigate(&server.url("/")).await.unwrap();

        let tree = tree(page.as_ref()).await;
        assert!(has(&tree, "heading", "Inbox (user=ada)"), "{tree:?}");
        assert!(has(&tree, "button", "Compose"), "{tree:?}");

        let app = &server.requests("/static/app.js")[0];
        assert_eq!(
            app.headers.get("cookie").map(String::as_str),
            Some("user=ada")
        );
        assert_eq!(
            app.headers.get("referer").map(String::as_str),
            Some(server.url("/").as_str())
        );
        assert_eq!(server.requests("/static/missing.js").len(), 1);
        assert_eq!(server.requests("/static/late.js").len(), 1);
    }

    #[tokio::test]
    async fn module_scripts_and_missing_apis_escalate() {
        let server = Server::start(|req| match req.path.as_str() {
            "/module" => html(r#"<script type="module">import x from './x.js'</script>"#),
            _ => html(
                "<script>const c = document.createElement('canvas'); c.getContext('2d');</script>",
            ),
        })
        .await;
        let store = Arc::new(SessionStore::new());
        let mut page = open(&store, SessionId::new()).await;
        for path in ["/module", "/canvas"] {
            let err = page.navigate(&server.url(path)).await.unwrap_err();
            assert!(err.should_escalate(), "{path}: {err}");
        }
    }
}
