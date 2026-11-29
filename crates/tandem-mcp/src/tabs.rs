//! Tools for waiting, closing tabs, taking the human's tabs and reading downloads.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;
use tandem_core::wait::WaitFor;
use tandem_core::{Action, NodeRef, TabId};

use crate::TandemServer;
use crate::server::{TabArgs, json_result, to_mcp};

/// Arguments for `wait_for`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WaitForArgs {
    /// Tab ID.
    pub tab: TabId,
    /// Wait until this text shows. Case and spacing do not matter.
    #[serde(default)]
    pub text: Option<String>,
    /// Wait until this text is gone, such as "Loading".
    #[serde(default)]
    pub gone: Option<String>,
    /// Alone: wait until this node is gone, such as a spinner. With `text` or `gone`:
    /// look only inside it.
    #[serde(default, rename = "ref")]
    pub target: Option<NodeRef>,
    /// How long to wait, at most 10000. 5000 by default.
    #[serde(default)]
    pub timeout_ms: Option<u32>,
}

impl WaitForArgs {
    /// The action these arguments ask for.
    pub(crate) fn action(self) -> Result<Action, String> {
        WaitFor::new(self.text, self.gone, self.target, self.timeout_ms)
            .map(WaitFor::into_action)
            .map_err(|e| e.to_string())
    }
}

/// Arguments for `read_download`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadDownloadArgs {
    /// Download ID from an action's `downloads`, such as `d1`.
    pub id: String,
}

#[tool_router(router = tabs_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(
        description = "Wait until `text` shows, `gone` text goes away, or the node `ref` \
                       goes away, for up to `timeout_ms` (5000 by default, at most 10000). \
                       Use it for pages that load or update late."
    )]
    async fn wait_for(
        &self,
        Parameters(args): Parameters<WaitForArgs>,
    ) -> Result<CallToolResult, McpError> {
        let tab = args.tab;
        let action = args
            .action()
            .map_err(|e| McpError::invalid_params(e, None))?;
        self.act(tab, action).await
    }

    #[tool(
        description = "List the human's own tabs that no agent holds, with their URL and \
                       title. `active` is the tab they are looking at. Pass an ID to \
                       take_tab to work in it."
    )]
    async fn list_human_tabs(&self) -> Result<CallToolResult, McpError> {
        json_result(&self.broker().human_tabs().await)
    }

    #[tool(
        description = "Take one of the human's tabs from list_human_tabs, with its page and \
                       logins as they are. Drive it like your own tabs. If the human clicks \
                       or types in it, they take it over and you must wait. Give it back \
                       with release_tab when you are done."
    )]
    async fn take_tab(
        &self,
        Parameters(args): Parameters<TabArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.broker()
            .take_tab(self.agent(), args.tab)
            .await
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true }))
    }

    #[tool(
        description = "Give a tab you took with take_tab back to the human. The tab stays \
                       open where it is."
    )]
    async fn release_tab(
        &self,
        Parameters(args): Parameters<TabArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.broker()
            .release_tab(self.agent(), args.tab)
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true }))
    }

    #[tool(
        description = "Close one of your tabs, such as a popup you are done with. A tab you \
                       took from the human cannot be closed. Give it back with release_tab."
    )]
    async fn close_tab(
        &self,
        Parameters(args): Parameters<TabArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.broker()
            .close_tab(self.agent(), args.tab)
            .map_err(to_mcp)?;
        json_result(&serde_json::json!({ "ok": true }))
    }

    #[tool(
        description = "Read a file you downloaded as text, up to 64 KB. Its ID comes in an \
                       action's `downloads`. Returns `text`, its full size in `bytes`, and \
                       `truncated`."
    )]
    async fn read_download(
        &self,
        Parameters(args): Parameters<ReadDownloadArgs>,
    ) -> Result<CallToolResult, McpError> {
        let text = self
            .broker()
            .read_download(self.agent(), &args.id)
            .await
            .map_err(to_mcp)?;
        json_result(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_for_checks_its_arguments() {
        let args: WaitForArgs =
            serde_json::from_value(serde_json::json!({ "tab": TabId::new(), "text": "Ready" }))
                .unwrap();
        assert!(matches!(
            args.action(),
            Ok(Action::Wait {
                timeout_ms: 5_000,
                ..
            })
        ));
        let args: WaitForArgs = serde_json::from_value(
            serde_json::json!({ "tab": TabId::new(), "text": "x", "timeout_ms": 60_000 }),
        )
        .unwrap();
        assert!(args.action().unwrap_err().contains("1 to 10000"));
    }
}
