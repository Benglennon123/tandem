//! The broker calls behind code mode's `tandem` object.
//!
//! `api.js` turns each method into an op name and a list of arguments. [`dispatch`] reads
//! them and calls the broker as the agent, with the same checks for every agent.

use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tandem_broker::Broker;

use super::fields;
use tandem_core::wait::WaitFor;
use tandem_core::{
    Action, AgentId, DevLogQuery, Evaluate, HistoryStep, NodeRef, ScreenshotOptions, SnapshotMode,
    SnapshotNode, SnapshotOptions, TabId,
};

/// Every op `api.js` sends.
pub const OPS: &[&str] = &[
    "openTab",
    "listTabs",
    "navigate",
    "snapshot",
    "locate",
    "click",
    "hover",
    "drag",
    "scroll",
    "typeText",
    "pressKey",
    "fillForm",
    "selectOption",
    "uploadFile",
    "requestHuman",
    "addSiteRule",
    "removeSiteRule",
    "handBack",
    "waitFor",
    "closeTab",
    "listHumanTabs",
    "takeTab",
    "releaseTab",
    "readDownload",
    "handleDialog",
    "screenshot",
    "evaluate",
    "logs",
    "previewTailor",
    "proposeTailor",
    "listTailors",
];

/// Reads argument `i` of `op` as a `T`. A missing argument reads as `null`.
fn arg<T: DeserializeOwned>(op: &str, args: &[Value], i: usize, what: &str) -> Result<T, String> {
    let value = args.get(i).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|e| format!("{op}: bad {what}: {e}"))
}

/// Reads argument `i` as an options object, `{}` when it is missing.
fn options(args: &[Value], i: usize) -> Value {
    match args.get(i) {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        _ => json!({}),
    }
}

/// Builds an action of `kind` from named fields plus the options object at `i`.
fn action(op: &str, kind: &str, fields: Value, args: &[Value], i: usize) -> Result<Action, String> {
    let mut all = options(args, i);
    if let (Value::Object(all), Value::Object(fields)) = (&mut all, fields) {
        all.extend(fields);
        all.insert("kind".to_owned(), json!(kind));
    }
    serde_json::from_value(all).map_err(|e| format!("{op}: bad arguments: {e}"))
}

/// One value or a list of them, as a list. `selectOption(tab, ref, "Red")` and
/// `selectOption(tab, ref, ["Red"])` mean the same.
fn list(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Array(items)) => Value::Array(items.clone()),
        Some(Value::Null) | None => json!([]),
        Some(one) => json!([one]),
    }
}

/// The point in `click(tab, { x, y })`. `Action` rounds it to whole CSS pixels.
fn point(target: &Value) -> Option<Value> {
    Some(json!({ "x": target.get("x")?, "y": target.get("y")? }))
}

/// The action `navigate(tab, target)` asks for: a URL, or `{ to: "back" }`.
fn navigation(op: &str, target: &Value) -> Result<Action, String> {
    let (url, to) = match target {
        Value::String(url) => (Some(url.as_str()), None),
        Value::Object(map) => {
            let to = map
                .get("to")
                .map(|to| serde_json::from_value::<HistoryStep>(to.clone()))
                .transpose()
                .map_err(|_| format!("{op}: bad to: expected back, forward or reload"))?;
            (map.get("url").and_then(Value::as_str), to)
        }
        _ => return Err(format!("{op}: bad target: expected a URL or {{ to }}")),
    };
    tandem_core::nav::action(url, to).map_err(|e| format!("{op}: {e}"))
}

/// The action `waitFor(tab, condition)` asks for.
fn wait(op: &str, condition: Value) -> Result<Action, String> {
    #[derive(serde::Deserialize)]
    struct Condition {
        text: Option<String>,
        gone: Option<String>,
        #[serde(rename = "ref")]
        target: Option<NodeRef>,
        timeout_ms: Option<u32>,
    }
    let c: Condition =
        serde_json::from_value(condition).map_err(|e| format!("{op}: bad condition: {e}"))?;
    WaitFor::new(c.text, c.gone, c.target, c.timeout_ms)
        .map(WaitFor::into_action)
        .map_err(|e| format!("{op}: {e}"))
}

/// The page `agent`'s tab is on, for reading relative URLs.
fn page_url(broker: &Broker, agent: AgentId, tab: TabId) -> Option<url::Url> {
    broker
        .tabs(agent)
        .into_iter()
        .find(|t| t.id == tab)
        .and_then(|t| t.url)
}

/// The navigate target, with a path such as `./page-2.html` resolved against the tab's
/// page, so a script need not hold an ID it saw in a URL.
fn relative(broker: &Broker, agent: AgentId, args: &[Value]) -> Option<Value> {
    let target = args.get(1)?;
    let Value::String(path) = target else {
        return Some(target.clone());
    };
    let tab = serde_json::from_value::<TabId>(args.first()?.clone()).ok();
    let base = tab.and_then(|tab| page_url(broker, agent, tab));
    let resolved = base.and_then(|base| tandem_recipes::site::resolve(base.as_str(), path));
    Some(resolved.map_or_else(|| target.clone(), Value::String))
}

/// `locate(tab, locator)`: the one node with that role, name and context, from the
/// tab's outline. Reads the interactive outline first and the full one if that finds
/// nothing. `seen` is the line the proving run matched, for the message on a miss.
///
/// # Errors
/// The message a script sees: bad arguments, a broker error, or the miss with what is
/// on the page now.
pub async fn locate(
    broker: &Broker,
    agent: AgentId,
    args: &[Value],
    seen: Option<&str>,
) -> Result<Value, String> {
    let op = "locate";
    let tab = arg::<TabId>(op, args, 0, "tab")?;
    let locator = arg::<tandem_recipes::Locator>(op, args, 1, "locator")?;
    locator.check().map_err(|e| format!("{op}: {e}"))?;
    let mut miss = None;
    for mode in [SnapshotMode::Interactive, SnapshotMode::Full] {
        let options = SnapshotOptions {
            mode,
            ..SnapshotOptions::default()
        };
        let snapshot = broker
            .snapshot(agent, tab, options)
            .await
            .map_err(|e| format!("{op}: {e}"))?;
        match tandem_recipes::locate(&snapshot.nodes, &locator) {
            Ok(found) => {
                let mut node = json!(subtree(&snapshot.nodes, &found.node));
                node["line"] = json!(found.line);
                return Ok(node);
            }
            // Several matches will not get fewer in the full outline.
            Err(m @ tandem_recipes::Miss::Ambiguous { .. }) => {
                miss = Some(m);
                break;
            }
            Err(m) => miss = Some(m),
        }
    }
    let message = miss.map_or_else(String::new, |m| m.message(&locator, seen));
    Err(format!("{op}: {message}"))
}

/// `found` with its children, as `find` gives them, so a script can find the controls
/// in a row it located.
fn subtree<'a>(nodes: &'a [SnapshotNode], found: &'a SnapshotNode) -> &'a SnapshotNode {
    fn walk<'a>(nodes: &'a [SnapshotNode], node_ref: &NodeRef) -> Option<&'a SnapshotNode> {
        nodes.iter().find_map(|n| {
            (n.node_ref.as_ref() == Some(node_ref))
                .then_some(n)
                .or_else(|| walk(&n.children, node_ref))
        })
    }
    found
        .node_ref
        .as_ref()
        .and_then(|r| walk(nodes, r))
        .unwrap_or(found)
}

/// `fillForm(tab, fields)`: `api.js` sends the object's entries in order. Labels are
/// found in the tab's interactive outline. Labels not there come back in `missing`.
async fn fill(broker: &Broker, agent: AgentId, args: &[Value]) -> Result<Value, String> {
    let op = "fillForm";
    let tab = arg::<TabId>(op, args, 0, "tab")?;
    let pairs = arg::<Vec<(String, Value)>>(op, args, 1, "fields")
        .map_err(|_| format!("{op}: pass {{ label or ref: value }}"))?;
    let nodes = if pairs.iter().all(|(key, _)| fields::is_ref(key)) {
        Vec::new()
    } else {
        let options = SnapshotOptions::default();
        let snapshot = broker.snapshot(agent, tab, options).await;
        snapshot.map_err(|e| format!("{op}: {e}"))?.nodes
    };
    let plan = fields::resolve(&nodes, &pairs).map_err(|e| format!("{op}: {e}"))?;
    let mut result = if plan.fields.is_empty() {
        json!({ "note": "no field here has these labels" })
    } else {
        let fill = action(op, "fill", json!({ "fields": plan.fields }), args, 2)?;
        let done = broker.act(agent, tab, fill).await;
        json!(done.map_err(|e| format!("{op}: {e}"))?)
    };
    if !plan.missing.is_empty() {
        result["missing"] = json!(plan.missing);
    }
    Ok(result)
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
    let node = || arg::<String>(op, args, 1, "ref");
    let err = |e: tandem_broker::BrokerError| format!("{op}: {e}");
    let act = |action: Action| async move {
        let tab = tab()?;
        let result = broker.act(agent, tab, action).await.map_err(err)?;
        Ok(json!(result))
    };
    match op {
        "openTab" => {
            let tab = broker.open_tab(agent).await.map_err(err)?;
            Ok(json!(tab))
        }
        "listTabs" => Ok(json!(broker.tabs(agent))),
        "navigate" => {
            let target = relative(broker, agent, args);
            act(navigation(op, target.as_ref().unwrap_or(&Value::Null))?).await
        }
        "locate" => locate(broker, agent, args, None).await,
        "snapshot" => {
            let options = serde_json::from_value::<SnapshotOptions>(options(args, 1))
                .map_err(|e| format!("{op}: bad options: {e}"))?;
            let snapshot = broker.snapshot(agent, tab()?, options).await.map_err(err)?;
            Ok(json!({
                "nodes": snapshot.nodes,
                "text": snapshot.text,
                "truncated": snapshot.truncated,
            }))
        }
        "click" => match args.get(1).filter(|a| a.is_object()) {
            Some(target) => {
                let at = point(target).ok_or_else(|| format!("{op}: bad point: give x and y"))?;
                act(action(op, "click_at", at, args, 2)?).await
            }
            None => act(action(op, "click", json!({ "ref": node()? }), args, 2)?).await,
        },
        "handleDialog" => {
            let accept = arg::<bool>(op, args, 1, "accept")?;
            let text = arg::<Option<String>>(op, args, 2, "text")?;
            act(Action::HandleDialog { accept, text }).await
        }
        "screenshot" => {
            let options = serde_json::from_value::<ScreenshotOptions>(options(args, 1))
                .map_err(|e| format!("{op}: bad options: {e}"))?;
            let shot = broker
                .screenshot(agent, tab()?, options)
                .await
                .map_err(err)?;
            Ok(json!({
                "mime": shot.mime,
                "base64": base64::engine::general_purpose::STANDARD.encode(&shot.bytes),
                "width": shot.width,
                "height": shot.height,
                "hint": shot.map.hint(),
                "cut": shot.cut,
            }))
        }
        "hover" => act(action(op, "hover", json!({ "ref": node()? }), args, 2)?).await,
        "drag" => {
            let to = arg::<String>(op, args, 2, "to")?;
            let fields = json!({ "from": node()?, "to": to });
            act(action(op, "drag", fields, args, 3)?).await
        }
        "scroll" => act(action(op, "scroll", json!({}), args, 1)?).await,
        "typeText" => {
            let text = arg::<String>(op, args, 2, "text")?;
            let fields = json!({ "ref": node()?, "text": text });
            act(action(op, "type", fields, args, 3)?).await
        }
        "pressKey" => {
            let key = arg::<String>(op, args, 1, "key")?;
            act(action(op, "press_key", json!({ "key": key }), args, 2)?).await
        }
        "fillForm" => fill(broker, agent, args).await,
        "selectOption" => {
            let values = list(args.get(2));
            let fields = json!({ "ref": node()?, "values": values });
            act(action(op, "select", fields, args, 3)?).await
        }
        "uploadFile" => {
            let fields = json!({ "ref": node()?, "paths": list(args.get(2)) });
            act(action(op, "upload", fields, args, 3)?).await
        }
        "requestHuman" => {
            let reason = arg::<String>(op, args, 1, "reason")?;
            let tab = tab()?;
            broker.request_human(agent, tab, reason).map_err(err)?;
            broker.shed_scripts(tab).await;
            Ok(Value::Null)
        }
        "addSiteRule" => {
            let text = arg::<String>(op, args, 1, "text")?;
            broker.add_site_rule(agent, tab()?, &text).map_err(err)?;
            Ok(Value::Null)
        }
        "removeSiteRule" => {
            let text = arg::<String>(op, args, 1, "text")?;
            broker.remove_site_rule(agent, tab()?, &text).map_err(err)?;
            Ok(Value::Null)
        }
        "handBack" => {
            let tab = tab()?;
            let waited = broker.human_request_age(tab);
            broker.agent_hand_back(agent, tab).map_err(err)?;
            if let Some(waited) = waited {
                tandem_telemetry::record(tandem_telemetry::Event::HumanRequestResolved {
                    by: tandem_telemetry::Actor::Agent,
                    wait_ms: u64::try_from(waited.as_millis()).unwrap_or(u64::MAX),
                });
            }
            Ok(Value::Null)
        }
        "waitFor" => act(wait(op, options(args, 1))?).await,
        "closeTab" => {
            broker.close_tab(agent, tab()?).map_err(err)?;
            Ok(Value::Null)
        }
        "listHumanTabs" => Ok(json!(broker.human_tabs(agent).await)),
        "takeTab" => {
            broker.take_tab(agent, tab()?).await.map_err(err)?;
            Ok(Value::Null)
        }
        "releaseTab" => {
            broker.release_tab(agent, tab()?).map_err(err)?;
            Ok(Value::Null)
        }
        "evaluate" => {
            let script = arg::<tandem_core::Script>(op, args, 1, "script")?;
            let rest = arg::<Option<Vec<Value>>>(op, args, 2, "args")?.unwrap_or_default();
            let script = Evaluate::new(script, rest).map_err(|e| format!("{op}: {e}"))?;
            broker.evaluate(agent, tab()?, script).await.map_err(err)
        }
        "logs" => {
            let query = serde_json::from_value::<DevLogQuery>(options(args, 1))
                .map_err(|e| format!("{op}: bad options: {e}"))?;
            let log = broker.dev_log(agent, tab()?, query).await.map_err(err)?;
            Ok(json!(log))
        }
        "previewTailor" | "proposeTailor" | "listTailors" => {
            super::tailors::dispatch(broker, agent, op, args).await
        }
        "readDownload" => {
            let id = arg::<String>(op, args, 0, "id")?;
            Ok(json!(broker.read_download(agent, &id).await.map_err(err)?))
        }
        other => Err(format!("unknown op `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_located_node_keeps_its_children() {
        let node = |r: &str, role: &str, children| SnapshotNode {
            node_ref: Some(r.into()),
            role: role.into(),
            children,
            ..SnapshotNode::default()
        };
        let page = vec![node(
            "e1",
            "table",
            vec![node("e2", "row", vec![node("e3", "button", vec![])])],
        )];
        let bare = node("e2", "row", vec![]);
        assert_eq!(subtree(&page, &bare).children[0].role, "button");
        let gone = node("e9", "row", vec![]);
        assert_eq!(subtree(&page, &gone), &gone);
    }

    #[test]
    fn every_op_is_bound_and_declared() {
        let bindings = super::super::BINDINGS;
        let declarations = [
            super::super::DECLARATIONS,
            super::super::TAILOR_DECLARATIONS,
        ]
        .concat();
        for op in OPS {
            let bound = [format!("call('{op}'"), format!("page('{op}'")];
            assert!(bound.iter().any(|b| bindings.contains(b)), "{op} not bound");
            assert!(
                declarations.contains(&format!("\n{op}("))
                    || declarations.contains(&format!("  {op}(")),
                "{op} not declared"
            );
        }
        // `find` runs in the sandbox, with no op behind it.
        assert!(declarations.contains("\nfind("));
        let bound = bindings.matches("call('").count() + bindings.matches("page('").count();
        assert_eq!(bound, OPS.len());
    }

    #[test]
    fn actions_take_named_fields_and_options() {
        let args = [json!("tab"), json!("e4"), json!({ "count": 2 })];
        let click = action("click", "click", json!({ "ref": "e4" }), &args, 2).unwrap();
        assert!(matches!(click, Action::Click { count: 2, .. }), "{click:?}");
        let err = action("click", "click", json!({}), &[], 2).unwrap_err();
        assert!(err.starts_with("click: bad arguments: "), "{err}");
        let args = [json!("tab"), json!({ "to": "bottom", "ref": "e9" })];
        let scroll = action("scroll", "scroll", json!({}), &args, 1).unwrap();
        assert!(
            matches!(scroll, Action::Scroll { pages: None, .. }),
            "{scroll:?}"
        );
        assert!(action("scroll", "scroll", json!({}), &[json!("tab")], 1).is_err());
        assert_eq!(
            navigation("navigate", &json!({ "to": "back" })),
            Ok(Action::Back)
        );
        assert!(navigation("navigate", &json!(5)).is_err());
        let at = point(&json!({ "x": 10.6, "y": 4 })).unwrap();
        let click = action("click", "click_at", at, &[], 2).unwrap();
        assert!(
            matches!(click, Action::ClickAt { x: 11, y: 4, .. }),
            "{click:?}"
        );
        assert!(point(&json!({ "x": 1 })).is_none());
        let below = point(&json!({ "x": -1, "y": 1 })).unwrap();
        assert!(action("click", "click_at", below, &[], 2).is_err());
        assert!(navigation("navigate", &json!({ "to": "up" })).is_err());
        assert!(navigation("navigate", &json!("javascript:alert(1)")).is_err());
        assert!(matches!(
            wait("waitFor", json!({ "gone": "Loading", "timeout_ms": 800 })),
            Ok(Action::Wait {
                timeout_ms: 800,
                ..
            })
        ));
        let args = [json!("tab"), json!("e2"), json!("Red")];
        let fields = json!({ "ref": "e2", "values": list(args.get(2)) });
        let select = action("selectOption", "select", fields, &args, 3).unwrap();
        assert!(matches!(&select, Action::Select { values, .. } if values == &["Red"]));
        let fields = json!({ "fields": [{ "ref": "e1", "value": true }] });
        let fill = action("fillForm", "fill", fields, &[], 2).unwrap();
        assert!(matches!(&fill, Action::Fill { fields } if fields[0].value == "true"));
        let press = action("pressKey", "press_key", json!({ "key": "Enter" }), &[], 2).unwrap();
        assert!(matches!(press, Action::PressKey { target: None, .. }));
        let err = wait("waitFor", json!({})).unwrap_err();
        assert_eq!(err, "waitFor: pass text, gone or ref");
    }
}
