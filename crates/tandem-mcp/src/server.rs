//! MCP tool definitions. One [`TandemServer`] per connected agent.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ErrorData as McpError, ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;
use tandem_broker::{Broker, BrokerError};
use tandem_core::{AgentId, EngineKind, TabId};

/// Arguments that name a tab.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TabArgs {
    /// Tab ID returned by `open_tab`.
    pub tab: TabId,
}

/// Arguments for `open_tab`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OpenTabArgs {
    /// Engine to open the tab in. Defaults to the light engine.
    #[serde(default)]
    pub engine: Option<EngineKind>,
}

/// Arguments for `navigate`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NavigateArgs {
    /// Tab ID.
    pub tab: TabId,
    /// Absolute URL to load.
    pub url: String,
}

/// Arguments for `request_human`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RequestHumanArgs {
    /// Tab ID.
    pub tab: TabId,
    /// What the human needs to do, for example "solve the CAPTCHA".
    pub reason: String,
}

/// MCP handler for one agent connection.
#[derive(Debug, Clone)]
pub struct TandemServer {
    broker: Arc<Broker>,
    agent: AgentId,
    tool_router: ToolRouter<Self>,
}

fn to_mcp(e: BrokerError) -> McpError {
    match e {
        BrokerError::UnknownTab(_) | BrokerError::NotOwner { .. } | BrokerError::NoBackend(_) => {
            McpError::invalid_params(e.to_string(), None)
        }
        BrokerError::Paused { .. } | BrokerError::Engine(_) => {
            McpError::internal_error(e.to_string(), None)
        }
    }
}

fn json_result(value: &impl serde::Serialize) -> Result<CallToolResult, McpError> {
    let text =
        serde_json::to_string(value).map_err(|e| McpError::internal_error(e.to_string(), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

#[tool_router]
impl TandemServer {
    /// Creates a handler for a new agent.
    #[must_use]
    pub fn new(broker: Arc<Broker>) -> Self {
        Self {
            broker,
            agent: AgentId::new(),
            tool_router: Self::tool_router(),
        }
    }

    /// The agent this connection represents.
    #[must_use]
    pub fn agent(&self) -> AgentId {
        self.agent
    }

    #[tool(description = "Open a new tab in your workspace. Returns its tab ID.")]
    async fn open_tab(
        &self,
        Parameters(args): Parameters<OpenTabArgs>,
    ) -> Result<CallToolResult, McpError> {
        let engine = args.engine.unwrap_or(EngineKind::Lite);
        let tab = self
            .broker
            .open_tab(self.agent, engine)
            .await
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "tab": tab }))
    }

    #[tool(description = "List the tabs in your workspace.")]
    async fn list_tabs(&self) -> Result<CallToolResult, McpError> {
        json_result(&self.broker.tabs(self.agent))
    }

    #[tool(description = "Load a URL in a tab.")]
    async fn navigate(
        &self,
        Parameters(args): Parameters<NavigateArgs>,
    ) -> Result<CallToolResult, McpError> {
        let url = url::Url::parse(&args.url)
            .map_err(|e| McpError::invalid_params(format!("bad url: {e}"), None))?;
        self.broker
            .navigate(self.agent, args.tab, url)
            .await
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true }))
    }

    #[tool(description = "Return the accessibility tree of a tab.")]
    async fn snapshot(
        &self,
        Parameters(args): Parameters<TabArgs>,
    ) -> Result<CallToolResult, McpError> {
        let tree = self
            .broker
            .snapshot(self.agent, args.tab)
            .await
            .map_err(to_mcp)?;
        json_result(&tree)
    }

    #[tool(
        description = "Ask the human to step in, for example for a CAPTCHA or 2FA. \
                          The tab pauses until the human hands it back."
    )]
    async fn request_human(
        &self,
        Parameters(args): Parameters<RequestHumanArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.broker
            .request_human(self.agent, args.tab, args.reason)
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for TandemServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("tandem", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "tandem is a browser shared with a human. Open a tab, navigate, read the \
             accessibility tree with snapshot. Call request_human when blocked by a login, \
             CAPTCHA or 2FA.",
            )
    }
}
