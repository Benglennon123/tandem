//! The broker calls behind code mode's `tandem` object.
//!
//! `api.js` turns each method into an op name and a list of arguments. [`dispatch`] reads
//! them and calls the broker as the agent, with the same checks as the tools.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tandem_broker::Broker;
use tandem_core::{AgentId, EngineKind, TabId};

/// Every op `api.js` sends.
pub const OPS: &[&str] = &[
    "openTab",
    "listTabs",
    "navigate",
    "snapshot",
    "click",
    "typeText",
    "requestHuman",
    "handBack",
    "escalate",
];

/// Options for `openTab`.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenTabOptions {
    #[serde(default)]
    engine: Option<EngineKind>,
}

/// Reads argument `i` of `op` as a `T`.
fn arg<T: DeserializeOwned>(op: &str, args: &[Value], i: usize, what: &str) -> Result<T, String> {
    let value = args.get(i).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|e| format!("{op}: bad {what}: {e}"))
}

/// Runs one op from the agent's code as `agent`. Errors are messages the code sees as a
/// thrown `Error`.
pub async fn dispatch(
    broker: &Broker,
    agent: AgentId,
    op: &str,
    args: &[Value],
) -> Result<Value, String> {
    let tab = || arg::<TabId>(op, args, 0, "tab");
    let node = || arg::<u64>(op, args, 1, "node ref");
    let err = |e: tandem_broker::BrokerError| format!("{op}: {e}");
    match op {
        "openTab" => {
            let options = match args.first() {
                None | Some(Value::Null) => OpenTabOptions::default(),
                Some(_) => arg::<OpenTabOptions>(op, args, 0, "options")?,
            };
            let engine = options.engine.unwrap_or(EngineKind::Lite);
            let tab = broker.open_tab(agent, engine).await.map_err(err)?;
            Ok(json!(tab))
        }
        "listTabs" => Ok(json!(broker.tabs(agent))),
        "navigate" => {
            let url = arg::<String>(op, args, 1, "url")?;
            let url = url::Url::parse(&url).map_err(|e| format!("{op}: bad url: {e}"))?;
            broker.navigate(agent, tab()?, url).await.map_err(err)?;
            Ok(Value::Null)
        }
        "snapshot" => Ok(json!(broker.snapshot(agent, tab()?).await.map_err(err)?)),
        "click" => {
            let engine = broker.click(agent, tab()?, node()?).await.map_err(err)?;
            Ok(json!(engine))
        }
        "typeText" => {
            let text = arg::<String>(op, args, 2, "text")?;
            let engine = broker
                .type_text(agent, tab()?, node()?, text)
                .await
                .map_err(err)?;
            Ok(json!(engine))
        }
        "requestHuman" => {
            let reason = arg::<String>(op, args, 1, "reason")?;
            broker.request_human(agent, tab()?, reason).map_err(err)?;
            Ok(Value::Null)
        }
        "handBack" => {
            broker.agent_hand_back(agent, tab()?).map_err(err)?;
            Ok(Value::Null)
        }
        "escalate" => {
            broker
                .escalate(agent, tab()?, EngineKind::Cef)
                .await
                .map_err(err)?;
            Ok(json!(EngineKind::Cef))
        }
        other => Err(format!("unknown op `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tandem_engine_lite::LiteEngine;
    use tandem_session::SessionStore;

    fn broker() -> Broker {
        let sessions = Arc::new(SessionStore::new());
        Broker::new(Arc::clone(&sessions)).with_backend(Arc::new(LiteEngine::new(sessions)))
    }

    #[test]
    fn every_op_is_bound_and_declared() {
        let bindings = include_str!("api.js");
        let declarations = include_str!("api.d.ts");
        for op in OPS {
            assert!(bindings.contains(&format!("call('{op}'")), "{op} not bound");
            assert!(
                declarations.contains(&format!("  {op}(")),
                "{op} not declared"
            );
        }
        // `find` runs in the sandbox, with no op behind it.
        assert!(declarations.contains("  find("));
        assert_eq!(bindings.matches("call('").count(), OPS.len());
    }

    #[tokio::test]
    async fn ops_drive_the_broker_as_the_agent() {
        let broker = broker();
        let agent = AgentId::new();
        let tab = dispatch(&broker, agent, "openTab", &[]).await.unwrap();
        let url = json!("data:text/html,<h1>Hi</h1><button>Go</button>");
        dispatch(&broker, agent, "navigate", &[tab.clone(), url])
            .await
            .unwrap();
        let tree = dispatch(&broker, agent, "snapshot", std::slice::from_ref(&tab))
            .await
            .unwrap();
        assert_eq!(tree["root"]["role"], "document");
        let tabs = dispatch(&broker, agent, "listTabs", &[]).await.unwrap();
        assert_eq!(tabs[0]["id"], tab);

        // Another agent cannot touch it.
        let other = dispatch(&broker, AgentId::new(), "snapshot", &[tab])
            .await
            .unwrap_err();
        assert!(other.starts_with("snapshot: "), "{other}");
    }

    #[tokio::test]
    async fn bad_arguments_say_which_one() {
        let broker = broker();
        let agent = AgentId::new();
        let err = dispatch(&broker, agent, "navigate", &[json!(5)])
            .await
            .unwrap_err();
        assert!(err.starts_with("navigate: bad "), "{err}");
        let err = dispatch(&broker, agent, "openTab", &[json!({ "engin": "cef" })])
            .await
            .unwrap_err();
        assert!(err.contains("bad options"), "{err}");
        let err = dispatch(&broker, agent, "nope", &[]).await.unwrap_err();
        assert_eq!(err, "unknown op `nope`");
    }
}
