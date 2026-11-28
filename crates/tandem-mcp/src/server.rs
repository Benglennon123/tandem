//! MCP tool definitions. One [`TandemServer`] per connected agent.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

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

/// Arguments for `click`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ClickArgs {
    /// Tab ID.
    pub tab: TabId,
    /// `node_ref` of the node to click, from the latest `snapshot` of this tab.
    pub node_ref: u64,
}

/// Arguments for `type_text`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TypeTextArgs {
    /// Tab ID.
    pub tab: TabId,
    /// `node_ref` of the field to type into, from the latest `snapshot` of this tab.
    pub node_ref: u64,
    /// Text to enter.
    pub text: String,
}

/// MCP handler for one agent connection.
#[derive(Debug, Clone)]
pub struct TandemServer {
    broker: Arc<Broker>,
    agent: AgentId,
    tool_router: ToolRouter<Self>,
    /// A random ID for this connection, sent with its telemetry events only.
    session: Arc<str>,
    /// Tool calls so far on this connection.
    calls: Arc<AtomicU64>,
}

/// The broker's error for the agent. `data.kind` carries [`BrokerError::code`], so
/// the agent and telemetry can tell kinds apart without reading the message.
fn to_mcp(e: BrokerError) -> McpError {
    let data = Some(serde_json::json!({ "kind": e.code() }));
    match e {
        BrokerError::UnknownTab(_) | BrokerError::NotOwner { .. } | BrokerError::NoBackend(_) => {
            McpError::invalid_params(e.to_string(), data)
        }
        BrokerError::Paused { .. }
        | BrokerError::CannotEscalate { .. }
        | BrokerError::Engine(_) => McpError::internal_error(e.to_string(), data),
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
        let tool_router = Self::tool_router();
        #[cfg(feature = "code-mode")]
        let tool_router = tool_router + Self::code_router();
        Self {
            broker,
            agent: AgentId::new(),
            tool_router,
            session: tandem_telemetry::random_id().into(),
            calls: Arc::default(),
        }
    }

    /// The broker this connection drives.
    #[cfg(feature = "code-mode")]
    pub(crate) fn broker(&self) -> &Broker {
        &self.broker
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

    #[tool(
        description = "List the tabs in your workspace. Each tab has its ID, engine \
                       (`lite` is headless, `cef` is a visible Chromium tab), its last URL, and \
                       `control`. You may act on a tab only when `control.state` is `agent`. \
                       `awaiting_human` means you asked for help and are waiting. `human` means \
                       the human took over and you must wait for them to hand back."
    )]
    async fn list_tabs(&self) -> Result<CallToolResult, McpError> {
        json_result(&self.broker.tabs(self.agent))
    }

    #[tool(
        description = "Load a URL in a tab. If the light engine cannot load it, call \
                       `escalate` and the tab reloads this URL in a visible Chromium tab."
    )]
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

    #[tool(
        description = "Return the accessibility tree of a tab. Each node has a `node_ref` \
                       to pass to `click` and `type_text`. Take a fresh snapshot after the \
                       page changes, since old refs may no longer exist."
    )]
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

    #[tool(
        description = "Click a node in a tab, by the `node_ref` from `snapshot`. If the light \
                       engine cannot click, the tab moves to a visible Chromium tab (same tab \
                       ID and cookies, the page reloads) and the click is retried once there. \
                       Returns the engine that performed it. Fails while the tab is paused \
                       for the human."
    )]
    async fn click(
        &self,
        Parameters(args): Parameters<ClickArgs>,
    ) -> Result<CallToolResult, McpError> {
        let engine = self
            .broker
            .click(self.agent, args.tab, args.node_ref)
            .await
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true, "engine": engine }))
    }

    #[tool(
        description = "Type text into a node in a tab, by the `node_ref` from `snapshot`. \
                       Escalates and retries once like `click`. Returns the engine that \
                       performed it. Fails while the tab is paused for the human."
    )]
    async fn type_text(
        &self,
        Parameters(args): Parameters<TypeTextArgs>,
    ) -> Result<CallToolResult, McpError> {
        let engine = self
            .broker
            .type_text(self.agent, args.tab, args.node_ref, args.text)
            .await
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true, "engine": engine }))
    }

    #[tool(
        description = "Take control back after `request_human`, once the human has finished \
                       or you no longer need help. Only works on a tab waiting on your own \
                       request. If the human took over the tab themselves, it stays paused \
                       until they hand it back. Does nothing if you already have control."
    )]
    async fn hand_back(
        &self,
        Parameters(args): Parameters<TabArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.broker
            .agent_hand_back(self.agent, args.tab)
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true }))
    }

    #[tool(
        description = "Move a tab from the light engine to a visible Chromium tab. Keeps the \
                       tab ID and cookies and reloads the last URL. In-page state such as \
                       unsaved form input is lost. Use it when a page does not work in the \
                       light engine. `click` and `type_text` do this on their own. Does \
                       nothing if the tab is already in Chromium."
    )]
    async fn escalate(
        &self,
        Parameters(args): Parameters<TabArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.broker
            .escalate(self.agent, args.tab, EngineKind::Cef)
            .await
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true, "engine": EngineKind::Cef }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for TandemServer {
    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, McpError> {
        let tool = request.name.to_string();
        let call = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(tab) = tab_of(request.arguments.as_ref()) {
            self.broker.note_tool_call(self.agent, tab, &tool);
        }
        let began = Instant::now();
        let tcc = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        let result = self.tool_router.call(tcc).await;
        let error = match &result {
            Ok(rmcp::model::CallToolResponse::Complete(r)) if r.is_error == Some(true) => {
                Some(TOOL_ERROR)
            }
            Ok(_) => None,
            Err(e) => Some(error_kind(e)),
        };
        tandem_telemetry::record(tandem_telemetry::Event::AgentToolCalled {
            tool,
            ok: error.is_none(),
            error,
            duration_ms: u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
            session: self.session.to_string(),
            call,
        });
        result
    }

    async fn on_initialized(&self, context: rmcp::service::NotificationContext<rmcp::RoleServer>) {
        let client = context
            .peer
            .peer_info()
            .map(|info| info.client_info.name.clone())
            .unwrap_or_default();
        tracing::info!(agent = %self.agent, %client, "agent connected");
        tandem_telemetry::record(tandem_telemetry::Event::AgentConnected {
            client,
            session: self.session.to_string(),
        });
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("tandem", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

/// The kind a tool that answered with an error result gets, such as `execute`
/// when the agent's code threw.
const TOOL_ERROR: &str = "tool_error";

/// The tab a call names, if its arguments have one.
fn tab_of(arguments: Option<&serde_json::Map<String, serde_json::Value>>) -> Option<TabId> {
    serde_json::from_value(arguments?.get("tab")?.clone()).ok()
}

/// A short fixed code for a failed call: the broker's code when it raised the
/// error, or the kind of MCP error otherwise. Never the message.
fn error_kind(e: &McpError) -> &'static str {
    let broker = e
        .data
        .as_ref()
        .and_then(|d| d.get("kind"))
        .and_then(serde_json::Value::as_str)
        .and_then(|kind| BrokerError::CODES.iter().find(|c| **c == kind));
    if let Some(code) = broker {
        return code;
    }
    match e.code {
        rmcp::model::ErrorCode::INVALID_PARAMS => "invalid_params",
        rmcp::model::ErrorCode::METHOD_NOT_FOUND => "unknown_tool",
        rmcp::model::ErrorCode::INTERNAL_ERROR => "internal",
        _ => "other",
    }
}

#[cfg(feature = "code-mode")]
macro_rules! code_mode_hint {
    () => {
        " For work that takes several steps, execute runs JavaScript against the same \
         actions in one call and returns only what the code returns, which keeps large \
         snapshots out of your context."
    };
}

#[cfg(not(feature = "code-mode"))]
macro_rules! code_mode_hint {
    () => {
        ""
    };
}

/// What the server tells agents. Builds with `execute` mention it.
const INSTRUCTIONS: &str = concat!(
    "tandem is a browser shared with a human. Open a tab, navigate, read the \
     accessibility tree with snapshot, then click and type_text by node_ref. Pages \
     the light engine cannot handle move to a visible Chromium tab on their own, or \
     call escalate. Call request_human when blocked by a login, CAPTCHA or 2FA, and \
     hand_back once the human is done. Check list_tabs for who has control.",
    code_mode_hint!(),
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_mention_execute_only_when_it_exists() {
        assert_eq!(
            INSTRUCTIONS.contains("execute"),
            cfg!(feature = "code-mode")
        );
    }

    #[test]
    fn failed_calls_get_a_fixed_kind_never_the_message() {
        let paused = to_mcp(BrokerError::Paused { tab: TabId::new() });
        assert_eq!(error_kind(&paused), "paused");
        let unknown = to_mcp(BrokerError::UnknownTab(TabId::new()));
        assert_eq!(error_kind(&unknown), "unknown_tab");
        let made_up = McpError::internal_error(
            "boom",
            Some(serde_json::json!({ "kind": "https://example.com" })),
        );
        assert_eq!(error_kind(&made_up), "internal");
        assert_eq!(
            error_kind(&McpError::invalid_params("bad", None)),
            "invalid_params"
        );
    }

    #[test]
    fn the_tab_comes_from_the_arguments() {
        let tab = TabId::new();
        let args = serde_json::json!({ "tab": tab, "url": "https://example.com" });
        assert_eq!(tab_of(args.as_object()), Some(tab));
        assert_eq!(tab_of(serde_json::json!({ "code": "1" }).as_object()), None);
        assert_eq!(tab_of(None), None);
    }
}
