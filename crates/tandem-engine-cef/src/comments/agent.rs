//! An agent's page and comments: describe a node for a comment the agent leaves, and
//! find a comment's element again. Both use the same page code as comment mode. Only
//! the main frame for now.

use serde_json::json;
use tandem_core::{ElementTarget, NodeRef};
use tandem_engine::EngineError;

use crate::agent::AgentPage;
use crate::agent::pointer::reply;
use crate::agent::snapshot::refs;

fn script(message: &str) -> EngineError {
    EngineError::Script(message.to_owned())
}

/// The DOM node a main frame ref names.
fn backend(node: &NodeRef) -> Result<i64, EngineError> {
    match refs::parse(node) {
        Some((0, backend)) => Ok(backend),
        Some(_) => Err(EngineError::Unsupported {
            what: "comments on an element inside a frame".to_owned(),
        }),
        None => Err(EngineError::StaleRef(node.clone())),
    }
}

impl AgentPage {
    /// How to find `node` again, and where it is.
    pub(crate) async fn describe_for_comment(
        &mut self,
        node: &NodeRef,
    ) -> Result<ElementTarget, EngineError> {
        let backend = backend(node)?;
        let devtools = self.devtools().await?;
        let resolved = devtools
            .call("DOM.resolveNode", json!({ "backendNodeId": backend }))
            .await
            .map_err(|_| EngineError::StaleRef(node.clone()))?;
        let object = reply::object_id(&resolved).ok_or_else(|| script("the node is gone"))?;
        let call = json!({
            "objectId": object,
            "functionDeclaration": super::describe_function(),
            "returnByValue": true,
        });
        let reply = devtools.call("Runtime.callFunctionOn", call).await?;
        let value = reply::returned(&reply).map_err(EngineError::Script)?;
        let ax = devtools
            .call(
                "Accessibility.getPartialAXTree",
                json!({ "backendNodeId": backend, "fetchRelatives": true }),
            )
            .await
            .unwrap_or_default();
        let (role, name) = reply::ax_chain(&ax, backend)
            .into_iter()
            .next()
            .map(|l| (l.role, l.name))
            .unwrap_or_default();
        super::described(&value, &role, &name)
            .map(|(target, _, _)| target)
            .ok_or_else(|| script("the element has no box"))
    }

    /// The ref of the element `target` names on the page now, or `None`.
    pub(crate) async fn find_comment_target(
        &mut self,
        target: &ElementTarget,
    ) -> Result<Option<NodeRef>, EngineError> {
        let devtools = self.devtools().await?;
        let params = json!({ "expression": super::find(target), "returnByValue": false });
        let reply = devtools.call("Runtime.evaluate", params).await?;
        let Some(object) = reply::returned_object(&reply) else {
            return Ok(None);
        };
        let described = devtools
            .call("DOM.describeNode", json!({ "objectId": object }))
            .await?;
        let backend = described
            .get("node")
            .and_then(|n| n.get("backendNodeId"))
            .and_then(serde_json::Value::as_i64);
        Ok(backend.map(|b| NodeRef(format!("e{b}"))))
    }
}
