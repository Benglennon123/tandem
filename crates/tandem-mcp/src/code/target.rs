//! What a script may leave out of a call: the tab, and a ref it names by role and name.
//!
//! `api.js` sends `null` for a tab left out. [`fill_tab`] puts in the agent's current
//! tab, from the broker, or opens one for a first `navigate`. [`queries`] says which
//! arguments are `{ role, name, near }` objects standing for a ref, which the run turns
//! into refs with a traced `locate`, so a recipe sees the same calls either way.

use serde_json::Value;
use tandem_broker::Broker;
use tandem_core::{AgentId, TabId};

/// Ops whose first argument is not a tab.
const NO_TAB: &[&str] = &[
    "openTab",
    "listTabs",
    "listHumanTabs",
    "readDownload",
    "comments",
    "openComment",
    "resolveComment",
];

/// Ops that take a tab the agent does not hold yet, so it is never filled in.
const GIVEN_TAB: &[&str] = &["takeTab", "releaseTab"];

/// Puts the agent's current tab in `args[0]` when the script left it out, and notes the
/// tab the call works in as the current one.
///
/// # Errors
/// The message a script sees when it left the tab out and has none to use.
pub async fn fill_tab(
    broker: &Broker,
    agent: AgentId,
    op: &str,
    args: &mut Vec<Value>,
) -> Result<(), String> {
    if NO_TAB.contains(&op) {
        return Ok(());
    }
    if args.is_empty() {
        args.push(Value::Null);
    }
    let given = serde_json::from_value::<TabId>(args[0].clone()).ok();
    let tab = match given {
        Some(tab) => tab,
        None if !args[0].is_null() || GIVEN_TAB.contains(&op) => return Ok(()),
        None => match broker.current_tab(agent) {
            Some(tab) => tab,
            None if op == "navigate" => broker
                .open_tab(agent)
                .await
                .map_err(|e| format!("{op}: {e}"))?,
            None => {
                return Err(format!(
                    "{op}: no tab yet. Start with tandem.navigate(url), or pass a tab"
                ));
            }
        },
    };
    args[0] = serde_json::json!(tab);
    broker.use_tab(agent, tab);
    Ok(())
}

/// The arguments of `op` that are a `{ role, name, near }` query where a ref goes.
pub fn queries(op: &str, args: &[Value]) -> Vec<usize> {
    let slots: &[usize] = match op {
        "click" | "hover" | "typeText" | "selectOption" | "uploadFile" | "addComment" => &[1],
        "drag" => &[1, 2],
        _ => &[],
    };
    slots
        .iter()
        .copied()
        .filter(|&i| args.get(i).is_some_and(is_query))
        .collect()
}

/// Whether `value` names a node by role, name or near, rather than a point or a ref.
fn is_query(value: &Value) -> bool {
    value.as_object().is_some_and(|map| {
        ["role", "name", "near"]
            .iter()
            .any(|k| map.contains_key(*k))
            && !map.contains_key("x")
            && !map.contains_key("y")
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn queries_stand_where_refs_go() {
        let q = json!({ "role": "button", "name": "Save" });
        assert_eq!(queries("click", &[json!(null), q.clone()]), vec![1]);
        assert!(queries("click", &[json!(null), json!({ "x": 1, "y": 2 })]).is_empty());
        assert!(queries("click", &[json!(null), json!("e4")]).is_empty());
        assert_eq!(
            queries("drag", &[json!(null), q.clone(), q.clone()]),
            vec![1, 2]
        );
        assert_eq!(
            queries("typeText", &[json!(null), q.clone(), json!("x")]),
            vec![1]
        );
        // Options objects are never queries.
        assert!(queries("scroll", &[json!(null), json!({ "to": "down" })]).is_empty());
        assert!(queries("locate", &[json!(null), q]).is_empty());
    }
}
