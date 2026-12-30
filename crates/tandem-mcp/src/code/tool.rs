//! The `execute` tool. Built only with the `code-mode` feature.

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, tool, tool_router};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tandem_codemode::Outcome;
use tandem_core::{AgentId, TabId};
use tandem_recipes::Mode;

use super::MAX_RESULT_BYTES;
use super::run::{Globals, run};
use crate::TandemServer;

/// Adds the tailor methods to the `code` argument of `execute`, for a browser with
/// tailors on. The tool's own description is at the length clients show.
pub(crate) fn add_tailors(router: &mut ToolRouter<TandemServer>) {
    let Some(route) = router.map.get_mut("execute") else {
        return;
    };
    let mut schema = (*route.attr.input_schema).clone();
    let code = schema
        .get_mut("properties")
        .and_then(|p| p.get_mut("code"))
        .and_then(Value::as_object_mut);
    if let Some(code) = code {
        let before = code
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let more = format!("{before}\n\n```ts\n{}```", super::TAILOR_DECLARATIONS);
        code.insert("description".to_owned(), Value::String(more));
    }
    route.attr.input_schema = std::sync::Arc::new(schema);
}

/// Arguments for `execute`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub(crate) struct ExecuteArgs {
    /// The body of an async function, whose calls are synchronous. Actions wait for the
    /// page and return what changed, so chain steps in one run, with no sleeps or fresh
    /// snapshot between or after. `return` only what you need, as JSON. A failed call throws and
    /// quotes your line. `console.log` lines come back. No fetch, timers, require or
    /// files. Limits: 60 s, 128 MB of heap, 64 KB of returned JSON.
    ///
    /// Change many rows in one run, not one run per row:
    ///
    /// ```js
    /// for (;;) {
    ///   for (const row of tandem.find(tandem.snapshot(), { role: 'row', name: 'Pending' })) {
    ///     const [edit] = tandem.find(row, { role: 'button', name: 'Edit' });
    ///     // act on edit.ref
    ///   }
    ///   const [next] = tandem.find(tandem.snapshot(), { role: 'link', name: 'Next' });
    ///   if (!next) break;
    ///   tandem.click(next.ref);
    /// }
    /// ```
    pub code: String,
    /// Inputs the code reads as `params`, such as `{ "customer": "Hana Kim" }`.
    #[serde(default)]
    pub params: Option<Map<String, Value>>,
    /// A tab the code reads as `tab`, and calls that leave their tab out work in.
    #[serde(default)]
    pub tab: Option<TabId>,
    /// What you are doing, in one short line the human sees beside your tab, such as
    /// "Booking a table for two on Friday". Pass it on the first run and when it changes.
    #[serde(default)]
    pub task: Option<String>,
}

#[tool_router(router = code_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(description = concat!(
        "Run JavaScript on the `tandem` API. Only tabs persist between \
         runs. Reuse yours.\n\n```ts\n",
        include_str!("api.d.ts"),
        "```"
    ))]
    async fn execute(
        &self,
        Parameters(args): Parameters<ExecuteArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let agent = self.agent();
        if let Some(task) = &args.task {
            self.broker().set_task(agent, task);
        }
        let names: Vec<String> = args
            .params
            .as_ref()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default();
        let globals = Globals {
            params: args.params,
            tab: args.tab,
        };
        let code_bytes = args.code.len();
        let began = std::time::Instant::now();
        let before = super::approval::before(self.broker(), agent);
        let had_none = self.broker().tabs(agent).is_empty();
        let (outcome, trace, bytes, ops) =
            run(self.broker(), agent, &args.code, globals, Mode::Prove).await?;
        let calls = trace.calls();
        let ok = outcome.result.is_ok();
        let took = began.elapsed();
        let signed_in = if tandem_telemetry::usage_allowed() {
            self.broker().signed_in(agent).await
        } else {
            None
        };
        self.record_script(&outcome, ops, took, signed_in);
        tracing::info!(%agent, calls, ok, "code mode run");
        // A run that worked is what save_recipe keeps.
        if ok && self.broker().recipes().is_some() {
            self.broker()
                .set_proven(agent, trace.proven(args.code, names));
        }
        // A held action waits for the human here, so the agent hears the answer in
        // this call instead of ending its turn.
        let mut extra = Map::new();
        super::approval::wait(self.broker(), agent, &before, &context, &mut extra).await;
        extra.extend(site_rule_fields(self.broker(), agent));
        if had_none {
            extra.extend(left_tab_fields(self.broker(), agent).await);
        }
        let result = render(outcome, extra);
        super::bytes::log(
            "execute",
            agent,
            code_bytes,
            &bytes.attribute(&text(&result)),
        );
        Ok(result)
    }
}

impl TandemServer {
    /// Records how one `execute` run went: its calls by op, and for a failed run
    /// the kind of failure. Never the code, its result or its error message.
    fn record_script(
        &self,
        outcome: &Outcome,
        ops: Vec<(&'static str, u32)>,
        took: std::time::Duration,
        signed_in: Option<bool>,
    ) {
        let (error, failed_op) = match &outcome.result {
            Ok(_) => (None, None),
            Err(message) => {
                let (kind, op) = tandem_telemetry::script_error(message, super::api::OPS);
                (Some(kind), op)
            }
        };
        tandem_telemetry::record(tandem_telemetry::Event::AgentScriptRan(
            tandem_telemetry::Script {
                session: self.session().to_owned(),
                ok: error.is_none(),
                error,
                failed_op,
                duration_ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
                ops,
                signed_in,
            },
        ));
    }
}

/// Tells the agent the rules even if its code returned something else.
pub(crate) fn site_rule_fields(
    broker: &tandem_broker::Broker,
    agent: AgentId,
) -> Map<String, Value> {
    let mut fields = Map::new();
    let briefs = broker.take_site_rule_briefs(agent);
    if !briefs.is_empty() {
        fields.insert("site_rules".into(), json!(briefs));
    }
    fields
}

/// Points an agent that began a run with no tab to those an earlier connection of its
/// app left open. Says nothing once it took a tab, or when there are none.
async fn left_tab_fields(broker: &tandem_broker::Broker, agent: AgentId) -> Map<String, Value> {
    let mut fields = Map::new();
    if broker.tabs(agent).iter().any(|t| t.taken) {
        return fields;
    }
    let left = broker.left_tabs(agent).await;
    if left > 0 {
        let note = format!(
            "{left} open from your app's earlier connection. To go on in one, takeTab \
             a `left` tab from listHumanTabs()"
        );
        fields.insert("left_tabs".into(), json!(note));
    }
    fields
}

/// The text a tool result sends the agent.
pub(crate) fn text(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.as_str()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The tool result for one run: the value and logs, or the error and logs, plus any
/// `extra` fields.
pub(crate) fn render(outcome: Outcome, extra: Map<String, Value>) -> CallToolResult {
    let Outcome { result, logs } = outcome;
    let result = result.and_then(|value| {
        let size = serde_json::to_string(&value).map_or(0, |s| s.len());
        if size > MAX_RESULT_BYTES {
            Err(format!(
                "the return value is {} KB, over the {} KB limit. Return less, for example \
                 with tandem.find",
                size.div_ceil(1024),
                MAX_RESULT_BYTES / 1024
            ))
        } else {
            Ok(value)
        }
    });
    let mut body = match &result {
        Ok(value) => json!({ "result": value }),
        Err(message) => json!({ "error": message }),
    };
    if let Value::Object(map) = &mut body {
        if !logs.is_empty() {
            map.insert("logs".into(), json!(logs));
        }
        map.extend(extra);
    }
    let content = vec![ContentBlock::text(body.to_string())];
    match result {
        Ok(_) => CallToolResult::success(content),
        Err(_) => CallToolResult::error(content),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(result: &CallToolResult) -> String {
        serde_json::to_value(result).unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn results_and_logs_render_as_json() {
        let ok = render(
            Outcome {
                result: Ok(json!([1, 2])),
                logs: vec!["hi".into()],
            },
            Map::new(),
        );
        assert_eq!(ok.is_error, Some(false));
        assert_eq!(text(&ok), r#"{"logs":["hi"],"result":[1,2]}"#);

        let err = render(
            Outcome {
                result: Err("boom".into()),
                logs: vec![],
            },
            Map::new(),
        );
        assert_eq!(err.is_error, Some(true));
        assert_eq!(text(&err), r#"{"error":"boom"}"#);
    }

    #[test]
    fn oversized_results_ask_for_less() {
        let big = render(
            Outcome {
                result: Ok(json!("x".repeat(MAX_RESULT_BYTES))),
                logs: vec![],
            },
            Map::new(),
        );
        assert_eq!(big.is_error, Some(true));
        assert!(text(&big).contains("over the 64 KB limit"));
    }

    #[test]
    fn the_description_states_the_real_limits() {
        let limits = tandem_codemode::Limits::default();
        let tools = TandemServer::code_router().list_all();
        let schema = serde_json::to_string(&tools[0].input_schema).unwrap();
        let description = format!("{}{schema}", tools[0].description.as_deref().unwrap());
        assert!(description.contains(&format!("{} s", limits.time.as_secs())));
        assert!(description.contains(&format!("{} MB", limits.heap_bytes / (1024 * 1024))));
        assert!(description.contains(&format!("{} KB", MAX_RESULT_BYTES / 1024)));
        assert!(description.contains("declare const tandem"));
    }

    #[test]
    fn the_code_argument_shows_a_bulk_loop() {
        let tools = TandemServer::code_router().list_all();
        let code = &tools[0].input_schema["properties"]["code"]["description"];
        let code = code.as_str().unwrap();
        assert!(code.contains("one run, not one run per row"), "{code}");
        assert!(code.contains("for (const row of tandem.find("), "{code}");
    }

    #[test]
    fn tailor_methods_show_only_when_added() {
        let code = |router: &ToolRouter<TandemServer>| {
            let tools = router.list_all();
            tools[0].input_schema["properties"]["code"]["description"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let mut router = TandemServer::code_router();
        assert!(!code(&router).contains("previewTailor("));
        add_tailors(&mut router);
        let with = code(&router);
        assert!(with.contains("  previewTailor("), "{with}");
        assert!(with.contains("one run, not one run per row"));
    }

    #[test]
    fn the_description_fits_what_clients_show() {
        // Claude Code cuts a tool description after 4096 characters, so an API past that
        // is never seen.
        let tools = TandemServer::code_router().list_all();
        let description = tools[0].description.as_deref().unwrap();
        assert!(
            description.chars().count() <= 4096,
            "{} characters",
            description.chars().count()
        );
    }
}
