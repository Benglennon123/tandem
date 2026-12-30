//! The MCP server for one agent connection: [`TandemServer`], its instructions and its
//! telemetry. Agents drive tandem through `execute` in [`crate::code`], plus
//! [`crate::screenshot`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ErrorData as McpError, ServerHandler, tool_handler};
use tandem_broker::{Broker, BrokerError};
use tandem_core::{AgentId, TabId};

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
pub(crate) fn to_mcp(e: BrokerError) -> McpError {
    let data = Some(serde_json::json!({ "kind": e.code() }));
    match e {
        BrokerError::UnknownTab(_)
        | BrokerError::NotOwner { .. }
        | BrokerError::NoBackend
        | BrokerError::UnknownDownload(_)
        | BrokerError::NotText { .. }
        | BrokerError::Upload(_)
        | BrokerError::HumansTab(_)
        | BrokerError::NotTaken(_)
        | BrokerError::ScriptWaits
        | BrokerError::SiteRule(_)
        | BrokerError::TailorsOff
        | BrokerError::Tailor(_) => McpError::invalid_params(e.to_string(), data),
        BrokerError::Paused { .. }
        | BrokerError::AgentPaused
        | BrokerError::Stopped
        | BrokerError::NeedsApproval { .. }
        | BrokerError::ScriptsRefused { .. }
        | BrokerError::Engine(_)
        | BrokerError::DownloadPending(_)
        | BrokerError::DownloadFailed(_)
        | BrokerError::DownloadIo { .. } => McpError::internal_error(e.to_string(), data),
    }
}

#[cfg_attr(not(feature = "code-mode"), allow(dead_code))]
pub(crate) fn json_result(value: &impl serde::Serialize) -> Result<CallToolResult, McpError> {
    let text =
        serde_json::to_string(value).map_err(|e| McpError::internal_error(e.to_string(), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

impl TandemServer {
    /// Creates a handler for a new agent.
    #[must_use]
    pub fn new(broker: Arc<Broker>) -> Self {
        let tool_router = Self::screenshot_router();
        #[cfg(feature = "code-mode")]
        let tool_router = tool_router + Self::code_router();
        #[cfg(feature = "code-mode")]
        let tool_router = if broker.recipes().is_some() {
            tool_router + Self::recipes_router()
        } else {
            tool_router
        };
        #[cfg(feature = "code-mode")]
        let tool_router = {
            let mut tool_router = tool_router;
            if broker.tailors().is_some() {
                crate::code::tool::add_tailors(&mut tool_router);
            }
            tool_router
        };
        Self {
            broker,
            agent: AgentId::new(),
            tool_router,
            session: tandem_telemetry::random_id().into(),
            calls: Arc::default(),
        }
    }

    /// Names the agent from a request's own client info, once. A client on the
    /// stateless lifecycle, such as Claude Code since 2.1.330, asks `server/discover`
    /// and never sends `initialize`, so it introduces itself on every request.
    fn name_from_request(&self, meta: &rmcp::model::RequestMetaObject) {
        if self.broker.is_named(self.agent) {
            return;
        }
        let Some(client) = meta.client_info() else {
            return;
        };
        let name = client.title.clone().unwrap_or_else(|| client.name.clone());
        tracing::info!(agent = %self.agent, %name, client = %client.name, "agent named by its requests");
        self.broker.agent_connected(self.agent, name);
        tandem_telemetry::record(tandem_telemetry::Event::AgentConnected {
            client: client.name,
            session: self.session.to_string(),
        });
    }

    /// The broker this connection drives.
    pub(crate) fn broker(&self) -> &Broker {
        &self.broker
    }

    /// This connection's random ID for telemetry, as `agent_session`.
    #[cfg(feature = "code-mode")]
    pub(crate) fn session(&self) -> &str {
        &self.session
    }

    /// The agent this connection represents.
    #[must_use]
    pub fn agent(&self) -> AgentId {
        self.agent
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for TandemServer {
    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, McpError> {
        self.name_from_request(&context.meta);
        let tool = request.name.to_string();
        let call = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(tab) = tab_of(request.arguments.as_ref()) {
            self.broker.note_tool_call(self.agent, tab, &tool);
        }
        let began = Instant::now();
        // A paused or stopped agent runs nothing, not even a script that only computes.
        let result = match self.broker.admit(self.agent) {
            Err(e) => Err(to_mcp(e)),
            Ok(()) => {
                let run = RUNS.contains(&tool.as_str());
                if run {
                    self.broker.call_started(self.agent, &tool);
                }
                let tcc = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
                let result = self.tool_router.call(tcc).await;
                if run {
                    let ok = !matches!(
                        &result,
                        Err(_)
                            | Ok(rmcp::model::CallToolResponse::Complete(CallToolResult {
                                is_error: Some(true),
                                ..
                            }))
                    );
                    let ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
                    self.broker.call_ended(self.agent, ok, ms);
                }
                result
            }
        };
        // An agent can name any tool. Only ours are sent by name.
        let tool = if self.tool_router.has_route(&tool) {
            tool
        } else {
            "unknown".to_owned()
        };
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
            .with_instructions(instructions(self.broker.recipes().is_some()))
    }
}

/// The calls the agents page shows as runs: one script each.
const RUNS: [&str; 2] = ["execute", "run_recipe"];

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

/// What the server tells agents. `execute` is the way in.
const INSTRUCTIONS: &str = "tandem is a browser shared with a human. Drive it with \
     execute. Do a whole task in one run and one tab. Open another only to keep a \
     page's state.";

/// What a build with recipes on adds to the instructions.
const RECIPES_HINT: &str = " Recipes are on. Before a task, check list_recipes for the \
     site and run_recipe one that fits, which costs one call. After a task that worked \
     in one execute call, keep it with save_recipe so it can run again without you.";

/// The instructions, with recipes when they are on and code mode is built.
fn instructions(recipes: bool) -> String {
    let mut out = INSTRUCTIONS.to_owned();
    if recipes && cfg!(feature = "code-mode") {
        out.push_str(RECIPES_HINT);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(server: &TandemServer) -> Vec<String> {
        let mut names: Vec<_> = server
            .tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn agents_get_execute_and_screenshot() {
        let broker = Arc::new(Broker::new());
        let want: &[&str] = if cfg!(feature = "code-mode") {
            &["execute", "screenshot"]
        } else {
            &["screenshot"]
        };
        assert_eq!(names(&TandemServer::new(broker)), want);
    }

    #[test]
    fn instructions_mention_recipes_only_when_on() {
        assert!(!instructions(false).contains("recipe"));
        assert_eq!(
            instructions(true).contains("list_recipes"),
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
    fn a_client_without_initialize_is_named_by_its_requests() {
        let broker = Arc::new(Broker::new());
        let server = TandemServer::new(Arc::clone(&broker));
        let agent = server.agent();
        server.name_from_request(&rmcp::model::RequestMetaObject::default());
        assert!(!broker.is_named(agent));

        let mut meta = rmcp::model::RequestMetaObject::default();
        meta.set_client_info(
            Implementation::new("claude-code", "2.1.333").with_title("Claude Code"),
        );
        server.name_from_request(&meta);
        assert_eq!(broker.agent_name(agent), "Claude Code");

        // The first name stays.
        let mut other = rmcp::model::RequestMetaObject::default();
        other.set_client_info(Implementation::new("someone-else", "1"));
        server.name_from_request(&other);
        assert_eq!(broker.agent_name(agent), "Claude Code");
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
