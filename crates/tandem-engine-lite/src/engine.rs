//! [`EngineBackend`] implementation for the light engine.
//!
//! A load goes: fetch (or decode a `data:` URL), parse, fetch the parser's external
//! scripts, run scripts on V8 when the `v8` feature is on, then keep the document for
//! the accessibility tree. The page changes only if the whole load succeeds.

use std::sync::Arc;

use async_trait::async_trait;
use tandem_core::{AxTree, EngineKind, SessionId};
use tandem_engine::{EngineBackend, EngineError, Page};
use tandem_session::SessionStore;
use url::Url;

use crate::dom::Document;
use crate::error::LiteError;
use crate::net::{Destination, Fetcher};

/// The light engine. Cheap to clone, one per process.
#[derive(Debug, Clone)]
pub struct LiteEngine {
    sessions: Arc<SessionStore>,
    fetcher: Fetcher,
}

impl LiteEngine {
    /// Creates an engine that reads and writes cookies through `sessions`.
    #[must_use]
    pub fn new(sessions: Arc<SessionStore>) -> Self {
        let fetcher = Fetcher::new(Arc::clone(&sessions));
        Self { sessions, fetcher }
    }
}

#[async_trait]
impl EngineBackend for LiteEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Lite
    }

    async fn open_page(&self, session: SessionId) -> Result<Box<dyn Page>, EngineError> {
        tracing::debug!(%session, "opening lite page");
        Ok(Box::new(LitePage {
            session,
            sessions: Arc::clone(&self.sessions),
            fetcher: self.fetcher.clone(),
            url: None,
            document: Document::new(),
        }))
    }
}

/// One page in the light engine.
#[derive(Debug)]
pub struct LitePage {
    session: SessionId,
    /// Read by the script runtime for `document.cookie`.
    #[cfg_attr(not(feature = "v8"), allow(dead_code))]
    sessions: Arc<SessionStore>,
    fetcher: Fetcher,
    url: Option<Url>,
    document: Document,
}

impl LitePage {
    fn unsupported(what: &str) -> EngineError {
        EngineError::Unsupported {
            engine: EngineKind::Lite,
            what: what.to_owned(),
        }
    }

    /// The session this page belongs to.
    #[must_use]
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// Replaces the page with a parsed HTML document, as if it had been loaded from `url`.
    ///
    /// Scripts are not run. [`Page::navigate`] runs them.
    pub fn load_html(&mut self, url: Url, html: &str) {
        self.document = crate::parse::parse_document(html);
        tracing::debug!(%url, nodes = self.document.len(), "html loaded");
        self.url = Some(url);
    }

    /// Body of a `data:` URL as text, or `Unsupported` if it is not HTML or plain text.
    fn decode_data_url(url: &Url) -> Result<String, EngineError> {
        let invalid = |reason: String| EngineError::Navigation {
            url: url.clone(),
            reason,
        };
        let data = data_url::DataUrl::process(url.as_str())
            .map_err(|e| invalid(format!("bad data url: {e:?}")))?;
        let html = data.mime_type().matches("text", "html");
        if !html && !data.mime_type().matches("text", "plain") {
            return Err(Self::unsupported("non-html data url"));
        }
        let (bytes, _fragment) = data
            .decode_to_vec()
            .map_err(|e| invalid(format!("bad base64: {e:?}")))?;
        let charset = data.mime_type().get_parameter("charset");
        let text = crate::net::decode_html(&bytes, charset);
        Ok(if html { text } else { plain_text_page(&text) })
    }

    /// Fetches `url` and returns the final URL and its HTML.
    async fn fetch_document(&self, url: &Url) -> Result<(Url, String), LiteError> {
        let response = self
            .fetcher
            .fetch(self.session, url, Destination::Document, None)
            .await?;
        let html = if response.is_html() {
            response.html_text()
        } else if response.is_text() {
            plain_text_page(&response.text())
        } else {
            let mime = response.mime.unwrap_or_default();
            return Err(LiteError::unsupported(format!("content type {mime}")));
        };
        tracing::debug!(%url, final_url = %response.url, status = response.status, "document fetched");
        Ok((response.url, html))
    }

    /// Runs the page's scripts and returns the document they leave and the page URL.
    #[cfg(feature = "v8")]
    async fn run_scripts(
        &self,
        url: Url,
        document: Document,
    ) -> Result<(Url, Document), LiteError> {
        use crate::js::{self, HostRequest, PageEnv, ScriptJob, ScriptKind};

        let base = base_url(&document, &url);
        let mut jobs = Vec::new();
        for script in document.scripts() {
            let nomodule = document
                .get(script.node)
                .is_some_and(|n| n.attr("nomodule").is_some());
            match js::classify_script(script.kind.as_deref(), nomodule) {
                ScriptKind::Skip => continue,
                ScriptKind::Module => return Err(LiteError::unsupported("module scripts")),
                ScriptKind::Classic => {}
            }
            let Some(src) = script.src.as_deref() else {
                jobs.push(ScriptJob {
                    node: script.node,
                    name: format!("inline script in {url}"),
                    source: script.source,
                });
                continue;
            };
            let Ok(src) = base.join(src) else { continue };
            match self.fetch_script(&src, &url).await {
                Ok(source) => jobs.push(ScriptJob {
                    node: script.node,
                    name: src.to_string(),
                    source,
                }),
                Err(LiteError::Unsupported(what)) => return Err(LiteError::Unsupported(what)),
                // A browser fires `error` on the element and carries on.
                Err(e) => tracing::debug!(%src, error = %e, "script failed to load"),
            }
        }

        let env = PageEnv {
            url: url.clone(),
            base,
            session: self.session,
            sessions: Arc::clone(&self.sessions),
            user_agent: crate::net::USER_AGENT.to_owned(),
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        js::spawn_page(document, env, jobs, tx)?;
        while let Some(message) = rx.recv().await {
            match message {
                HostRequest::FetchScript { url: src, reply } => {
                    let _ = reply.send(self.fetch_script(&src, &url).await);
                }
                HostRequest::Done(result) => {
                    let outcome = result?;
                    return Ok((outcome.url, outcome.document));
                }
            }
        }
        Err(LiteError::Script("script thread stopped".into()))
    }

    /// Without V8, scripts are skipped and the parsed document is kept as is.
    #[cfg(not(feature = "v8"))]
    async fn run_scripts(
        &self,
        url: Url,
        document: Document,
    ) -> Result<(Url, Document), LiteError> {
        let scripts = document.scripts().len();
        if scripts > 0 {
            tracing::debug!(%url, scripts, "scripts skipped, built without v8");
        }
        Ok((url, document))
    }

    /// Fetches a classic script's source. HTTP errors count as a failed load.
    #[cfg(feature = "v8")]
    async fn fetch_script(&self, src: &Url, page: &Url) -> Result<String, LiteError> {
        if src.scheme() == "data" {
            let data = data_url::DataUrl::process(src.as_str())
                .map_err(|_| LiteError::BadRedirect(src.clone()))?;
            let (bytes, _) = data
                .decode_to_vec()
                .map_err(|_| LiteError::BadRedirect(src.clone()))?;
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        let response = self
            .fetcher
            .fetch(self.session, src, Destination::Script, Some(page))
            .await?;
        if response.status >= 400 {
            return Err(LiteError::Request {
                url: src.clone(),
                reason: format!("status {}", response.status),
            });
        }
        Ok(response.text())
    }

    /// Loads `url` without touching the page, and returns the final URL and document.
    async fn load(&self, url: &Url) -> Result<(Url, Document), LiteError> {
        let (final_url, html) = if url.as_str() == "about:blank" {
            (url.clone(), String::new())
        } else if url.scheme() == "data" {
            let html = Self::decode_data_url(url).map_err(|e| match e {
                EngineError::Unsupported { what, .. } => LiteError::Unsupported(what),
                other => LiteError::Request {
                    url: url.clone(),
                    reason: other.to_string(),
                },
            })?;
            (url.clone(), html)
        } else {
            self.fetch_document(url).await?
        };
        let document = crate::parse::parse_document(&html);
        self.run_scripts(final_url, document).await
    }
}

/// The document base URL: the first `<base href>`, else the page URL.
#[cfg_attr(not(feature = "v8"), allow(dead_code))]
fn base_url(document: &Document, url: &Url) -> Url {
    document
        .descendants(Document::ROOT)
        .into_iter()
        .filter_map(|id| document.get(id))
        .find(|n| n.tag() == Some("base") && n.attr("href").is_some())
        .and_then(|n| n.attr("href"))
        .and_then(|href| url.join(href).ok())
        .unwrap_or_else(|| url.clone())
}

/// Wraps plain text in a `pre`, as a browser shows a text file.
fn plain_text_page(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    out.push_str("<pre>");
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            c => out.push(c),
        }
    }
    out.push_str("</pre>");
    out
}

#[async_trait]
impl Page for LitePage {
    async fn navigate(&mut self, url: &Url) -> Result<(), EngineError> {
        tracing::debug!(session = %self.session, %url, "navigate");
        let (final_url, document) = self.load(url).await.map_err(|e| e.into_engine(url))?;
        tracing::debug!(%final_url, nodes = document.len(), "page loaded");
        self.document = document;
        self.url = Some(final_url);
        Ok(())
    }

    fn url(&self) -> Option<&Url> {
        self.url.as_ref()
    }

    async fn accessibility_tree(&self) -> Result<AxTree, EngineError> {
        Ok(crate::a11y::build(&self.document))
    }

    async fn click(&mut self, _node_ref: u64) -> Result<(), EngineError> {
        Err(Self::unsupported("click"))
    }

    async fn type_text(&mut self, _node_ref: u64, _text: &str) -> Result<(), EngineError> {
        Err(Self::unsupported("type"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blank_page_has_empty_document_tree() {
        let engine = LiteEngine::new(Arc::new(SessionStore::new()));
        let page = engine.open_page(SessionId::new()).await.unwrap();
        let tree = page.accessibility_tree().await.unwrap();
        assert_eq!(tree.root.role, "document");
        assert!(tree.root.children.is_empty());
    }

    #[tokio::test]
    async fn unsupported_navigation_asks_for_escalation() {
        let engine = LiteEngine::new(Arc::new(SessionStore::new()));
        let mut page = engine.open_page(SessionId::new()).await.unwrap();
        let err = page
            .navigate(&Url::parse("ftp://example.com/file").unwrap())
            .await
            .unwrap_err();
        assert!(err.should_escalate());
    }

    async fn page() -> Box<dyn Page> {
        LiteEngine::new(Arc::new(SessionStore::new()))
            .open_page(SessionId::new())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn data_url_loads_and_parses() {
        let mut page = page().await;
        let url = Url::parse("data:text/html,<h1>Hi</h1><a href=%22/x%22>Go</a>").unwrap();
        page.navigate(&url).await.unwrap();
        assert_eq!(page.url(), Some(&url));
        let tree = page.accessibility_tree().await.unwrap();
        let got: Vec<_> = tree
            .root
            .children
            .iter()
            .map(|n| (n.role.as_str(), n.name.as_deref()))
            .collect();
        assert_eq!(got, [("heading", Some("Hi")), ("link", Some("Go"))]);
    }

    #[tokio::test]
    async fn base64_data_url_and_about_blank() {
        let mut page = page().await;
        // "<button>OK</button>"
        let url = Url::parse("data:text/html;base64,PGJ1dHRvbj5PSzwvYnV0dG9uPg==").unwrap();
        page.navigate(&url).await.unwrap();
        let tree = page.accessibility_tree().await.unwrap();
        assert_eq!(tree.root.children[0].role, "button");

        page.navigate(&Url::parse("about:blank").unwrap())
            .await
            .unwrap();
        let tree = page.accessibility_tree().await.unwrap();
        assert!(tree.root.children.is_empty());
    }

    #[tokio::test]
    async fn non_html_data_url_escalates() {
        let mut page = page().await;
        let url = Url::parse("data:image/png;base64,AAAA").unwrap();
        let err = page.navigate(&url).await.unwrap_err();
        assert!(err.should_escalate());
        assert_eq!(page.url(), None);
    }
}
