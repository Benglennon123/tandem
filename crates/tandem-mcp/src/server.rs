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
use tandem_core::{Action, AgentId, EngineKind, HistoryStep, SnapshotOptions, TabId};

use crate::profile::ToolProfile;

/// Arguments that name a tab.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TabArgs {
    /// Tab ID returned by `open_tab`.
    pub tab: TabId,
}

/// Arguments for `navigate`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NavigateArgs {
    /// Tab ID.
    pub tab: TabId,
    /// URL to load. One with no scheme gets `https://`. One that starts with `/`, `?` or
    /// `./` is relative to the tab's page.
    #[serde(default)]
    pub url: Option<String>,
    /// Instead of a URL: `back`, `forward` or `reload`.
    #[serde(default)]
    pub to: Option<HistoryStep>,
}

impl NavigateArgs {
    /// The action these arguments ask for, with a relative URL read against `base`,
    /// the tab's page. Exactly one of `url` and `to` must be set.
    pub(crate) fn action(&self, base: Option<&url::Url>) -> Result<Action, String> {
        let resolved = self
            .url
            .as_deref()
            .zip(base)
            .and_then(|(url, base)| tandem_recipes::site::resolve(base.as_str(), url));
        let url = resolved.as_deref().or(self.url.as_deref());
        tandem_core::nav::action(url, self.to).map_err(|e| e.to_string())
    }
}

/// The page `agent`'s tab is on, for reading relative URLs.
pub(crate) fn page_url(broker: &Broker, agent: AgentId, tab: TabId) -> Option<url::Url> {
    broker
        .tabs(agent)
        .into_iter()
        .find(|t| t.id == tab)
        .and_then(|t| t.url)
}

/// Arguments for `snapshot`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SnapshotArgs {
    /// Tab ID.
    pub tab: TabId,
    /// What to read: the snapshot options.
    #[serde(flatten)]
    pub options: SnapshotOptions,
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
    /// Which tools this connection sees.
    profile: ToolProfile,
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
        | BrokerError::NoBackend(_)
        | BrokerError::UnknownDownload(_)
        | BrokerError::NotText { .. }
        | BrokerError::Upload(_)
        | BrokerError::HumansTab(_)
        | BrokerError::NotTaken(_) => McpError::invalid_params(e.to_string(), data),
        BrokerError::Paused { .. }
        | BrokerError::Engine(_)
        | BrokerError::DownloadPending(_)
        | BrokerError::DownloadFailed(_)
        | BrokerError::DownloadIo { .. } => McpError::internal_error(e.to_string(), data),
    }
}

pub(crate) fn json_result(value: &impl serde::Serialize) -> Result<CallToolResult, McpError> {
    let text =
        serde_json::to_string(value).map_err(|e| McpError::internal_error(e.to_string(), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

#[tool_router]
impl TandemServer {
    /// Creates a handler for a new agent, with every tool.
    #[must_use]
    pub fn new(broker: Arc<Broker>) -> Self {
        Self::with_profile(broker, ToolProfile::Full)
    }

    /// Creates a handler for a new agent that sees only `profile`'s tools.
    #[must_use]
    pub fn with_profile(broker: Arc<Broker>, profile: ToolProfile) -> Self {
        let tool_router = Self::tool_router()
            + Self::tabs_router()
            + Self::pointer_router()
            + Self::forms_router()
            + Self::see_router();
        #[cfg(feature = "code-mode")]
        let tool_router = tool_router + Self::code_router();
        #[cfg(feature = "code-mode")]
        let tool_router = if broker.recipes().is_some() {
            tool_router + Self::recipes_router()
        } else {
            tool_router
        };
        Self {
            broker,
            agent: AgentId::new(),
            tool_router: profile.apply(tool_router),
            profile,
            session: tandem_telemetry::random_id().into(),
            calls: Arc::default(),
        }
    }

    /// The broker this connection drives.
    pub(crate) fn broker(&self) -> &Broker {
        &self.broker
    }

    /// The agent this connection represents.
    #[must_use]
    pub fn agent(&self) -> AgentId {
        self.agent
    }

    /// Runs an action as this agent and returns its result as JSON.
    pub(crate) async fn act(&self, tab: TabId, action: Action) -> Result<CallToolResult, McpError> {
        let result = self
            .broker
            .act(self.agent, tab, action)
            .await
            .map_err(to_mcp)?;
        json_result(&result)
    }

    #[tool(description = "Open a new tab in your workspace. Returns its tab ID.")]
    async fn open_tab(&self) -> Result<CallToolResult, McpError> {
        let tab = self
            .broker
            .open_tab(self.agent, EngineKind::Cef)
            .await
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "tab": tab }))
    }

    #[tool(
        description = "List the tabs in your workspace. Each tab has its ID, engine, its \
                       last URL, `opener` for a tab a page opened, and `control`. You may act on a tab only when `control.state` is `agent`. \
                       `awaiting_human` means you asked for help and are waiting. `human` means \
                       the human took over and you must wait for them to hand back."
    )]
    async fn list_tabs(&self) -> Result<CallToolResult, McpError> {
        json_result(&self.broker.tabs(self.agent))
    }

    #[tool(
        description = "Load a URL in a tab, or go `to` back, forward or reload, and wait \
                       for the page to settle. Returns the page's url and title."
    )]
    async fn navigate(
        &self,
        Parameters(args): Parameters<NavigateArgs>,
    ) -> Result<CallToolResult, McpError> {
        let base = page_url(&self.broker, self.agent, args.tab);
        let action = args
            .action(base.as_ref())
            .map_err(|e| McpError::invalid_params(e, None))?;
        self.act(args.tab, action).await
    }

    #[tool(
        description = "Read a tab as compact text, one line per node. Nodes you can act on \
                       carry a `ref` to pass to other tools. `mode` is `interactive` (the \
                       default) or `full`. `ref` reads one subtree, `query` keeps matching \
                       nodes, `max_bytes` caps the text (24 KB by default)."
    )]
    async fn snapshot(
        &self,
        Parameters(args): Parameters<SnapshotArgs>,
    ) -> Result<CallToolResult, McpError> {
        let snapshot = self
            .broker
            .snapshot(self.agent, args.tab, args.options)
            .await
            .map_err(to_mcp)?;
        Ok(CallToolResult::success(vec![ContentBlock::text(
            snapshot.text,
        )]))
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
            .with_instructions(instructions(self.profile, self.broker.recipes().is_some()))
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
    "tandem is a browser shared with a human. Open a tab, navigate, read it with \
     snapshot, then click, type_text, fill_form, press_key and the other tools by ref. Each action \
     returns what changed, so take a new snapshot only when you need more. Call \
     request_human when blocked by a login, CAPTCHA or 2FA, and \
     hand_back once the human is done. Check list_tabs for who has control. To work in \
     a tab the human already has open, find it with list_human_tabs, take_tab it, and \
     release_tab when done.",
    code_mode_hint!(),
);

/// What the server tells agents in the code profile, where `execute` is the way in.
const CODE_INSTRUCTIONS: &str = "tandem is a browser shared with a human. Drive it with \
     execute, which runs JavaScript against the `tandem` API. Tabs live on between runs, so \
     return the IDs you need. Use screenshot to see what a snapshot cannot read, such as a \
     canvas. Call tandem.requestHuman when blocked by a login, CAPTCHA or 2FA.";

/// What a build with recipes on adds to the instructions.
const RECIPES_HINT: &str = " Recipes are on. Before a task, check list_recipes for the \
     site and run_recipe one that fits, which costs one call. After a task that worked \
     in one execute call, keep it with save_recipe so it can run again without you.";

/// The instructions for `profile`, with recipes when they are on and code mode is built.
fn instructions(profile: ToolProfile, recipes: bool) -> String {
    let mut out = match profile {
        ToolProfile::Full => INSTRUCTIONS,
        ToolProfile::Code => CODE_INSTRUCTIONS,
    }
    .to_owned();
    if recipes && cfg!(feature = "code-mode") {
        out.push_str(RECIPES_HINT);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "code-mode")]
    #[test]
    fn the_code_profile_keeps_only_execute_and_screenshot() {
        use tandem_session::SessionStore;
        let broker = Arc::new(Broker::new(Arc::new(SessionStore::new())));
        let server = TandemServer::with_profile(Arc::clone(&broker), ToolProfile::Code);
        let mut names: Vec<_> = server
            .tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["execute", "screenshot"]);
        assert!(TandemServer::new(broker).tool_router.list_all().len() > 20);
    }

    #[test]
    fn instructions_mention_recipes_only_when_on() {
        assert!(!instructions(ToolProfile::Full, false).contains("recipe"));
        assert_eq!(
            instructions(ToolProfile::Full, true).contains("list_recipes"),
            cfg!(feature = "code-mode")
        );
    }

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
    fn a_relative_url_is_read_against_the_page() {
        let args = |url: &str| NavigateArgs {
            tab: TabId::new(),
            url: Some(url.to_owned()),
            to: None,
        };
        let page = url::Url::parse("http://127.0.0.1:9/r/x/shop/search?category=mugs").unwrap();
        let nav = |url: &str| {
            Ok(Action::Navigate {
                url: url::Url::parse(url).unwrap(),
            })
        };
        assert_eq!(
            args("/r/x/shop/item/mug-258").action(Some(&page)),
            nav("http://127.0.0.1:9/r/x/shop/item/mug-258")
        );
        assert_eq!(
            args("?category=mugs&page=2").action(Some(&page)),
            nav("http://127.0.0.1:9/r/x/shop/search?category=mugs&page=2")
        );
        assert_eq!(
            args("example.com/a").action(Some(&page)),
            nav("https://example.com/a")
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
