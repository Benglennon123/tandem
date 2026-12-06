//! Local feature pages: the bench fixture server on 127.0.0.1, started for a run whose
//! list has pages under `{{BASE}}`, with one fixture run's address in its place. No
//! network.

use std::sync::Arc;

use super::list::{LOCAL, Site};
use crate::error::AgentbenchError;
use crate::server::{self, AppState};
use crate::state::RunId;

/// The fixture server, serving until dropped.
pub struct Server {
    base: String,
    task: tokio::task::JoinHandle<()>,
}

impl Server {
    /// Starts the fixture server on a free port.
    pub async fn start() -> Result<Self, AgentbenchError> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(AgentbenchError::Server)?;
        let port = listener
            .local_addr()
            .map_err(AgentbenchError::Server)?
            .port();
        let state = Arc::new(AppState::from_bench(Vec::new()));
        let task = tokio::spawn(async move {
            if let Err(e) = server::serve_on(listener, state).await {
                tracing::warn!(error = %e, "the fixture server stopped");
            }
        });
        Ok(Self {
            base: base(port, &RunId::random()),
            task,
        })
    }

    /// `site` with its address on this server.
    pub fn place(&self, site: &Site) -> Site {
        let mut site = site.clone();
        site.url = site.url.replace(LOCAL, &self.base);
        site
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn base(port: u16, run: &RunId) -> String {
    format!("http://127.0.0.1:{port}{}", run.base())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_feature_page_is_served_with_its_address_filled_in() {
        let server = Server::start().await.unwrap();
        let site = Site {
            name: "webgl".to_owned(),
            kind: "graphics".to_owned(),
            url: format!("{LOCAL}/features/webgl.html"),
            expect: vec!["h1".to_owned()],
            media: None,
            signin: false,
            known: None,
            step: None,
            shallow: false,
            journey: Vec::new(),
        };
        let placed = server.place(&site);
        assert!(
            placed.url.starts_with("http://127.0.0.1:"),
            "{}",
            placed.url
        );
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let rest = placed.url.trim_start_matches("http://");
        let (host, path) = rest.split_once('/').unwrap();
        let mut conn = tokio::net::TcpStream::connect(host).await.unwrap();
        let ask = format!("GET /{path} HTTP/1.0\r\nHost: {host}\r\n\r\n");
        conn.write_all(ask.as_bytes()).await.unwrap();
        let mut body = String::new();
        conn.read_to_string(&mut body).await.unwrap();
        assert!(body.contains("<h1>WebGL</h1>"), "{body}");
        assert!(!body.contains("{{BASE}}"), "{body}");
    }
}
