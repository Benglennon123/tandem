//! `comments`, `openComment`, `resolveComment` and `addComment`: an agent picks up
//! the human's page comments, fixes them in the code and says what it did. See
//! `docs/adr/0058-page-comments-for-coding-agents.md`.
//!
//! What a script gets back is kept small: one line per comment in the list, and the
//! element's ref, a short outline and a screenshot path when it opens one.

use serde_json::{Value, json};
use tandem_broker::{Broker, OpenedComment};
use tandem_core::{AgentId, Comment, CommentState, NodeRef, TabId};

/// A page as a script reads it: host and path, with no scheme.
fn place(comment: &Comment) -> String {
    let url = &comment.page;
    url.split_once("://")
        .map_or(url.as_str(), |(_, rest)| rest)
        .to_owned()
}

/// One comment in a list.
fn line(comment: &Comment) -> Value {
    let mut v = json!({
        "id": comment.id,
        "page": place(comment),
        "text": comment.text,
        "element": comment.target.label(),
        "state": match &comment.state {
            CommentState::Taken { agent } => format!("taken by {agent}"),
            other => other.word().to_owned(),
        },
    });
    if let Some(agent) = comment.by.agent() {
        v["by"] = json!(agent);
    }
    if let Some(reply) = &comment.reply {
        v["reply"] = json!(reply.text);
    }
    v
}

/// A comment the agent opened.
fn opened(broker: &Broker, o: &OpenedComment) -> Value {
    let c = &o.comment;
    let mut v = json!({
        "tab": o.tab,
        "ref": o.node,
        "text": c.text,
        "url": c.url,
        "element": c.target.label(),
        "context": c.context,
    });
    if c.viewport.width > 0 {
        v["viewport"] = json!(format!("{}x{}", c.viewport.width, c.viewport.height));
    }
    let shot = broker
        .comment_store()
        .and_then(|s| s.screenshot_path(c))
        .filter(|p| p.exists());
    if let Some(path) = shot {
        v["screenshot"] = json!(path.display().to_string());
    }
    if o.node.is_none() {
        let r = c.target.rect;
        v["note"] = json!(format!(
            "the element is not on the page now. It was at x {:.0}, y {:.0}, {:.0} by {:.0}, with css `{}`",
            r.x, r.y, r.width, r.height, c.target.css
        ));
    }
    v
}

/// Runs one of the comment ops for `agent`.
///
/// # Errors
/// The message a script sees: bad arguments, or a broker error.
pub async fn dispatch(
    broker: &Broker,
    agent: AgentId,
    op: &str,
    args: &[Value],
) -> Result<Value, String> {
    let err = |e: tandem_broker::BrokerError| format!("{op}: {e}");
    let text = |i: usize, what: &str| {
        args.get(i)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("{op}: pass the {what} as a string"))
    };
    match op {
        "comments" => {
            let o = args.first().cloned().unwrap_or(Value::Null);
            let site = o.get("site").and_then(Value::as_str);
            let all = match o.get("state").and_then(Value::as_str) {
                None | Some("open") => false,
                Some("all") => true,
                Some(other) => {
                    return Err(format!("{op}: state is \"open\" or \"all\", not {other:?}"));
                }
            };
            let list = broker.list_comments(agent, site, all).map_err(err)?;
            Ok(Value::Array(list.iter().map(line).collect()))
        }
        "openComment" => {
            let id = text(0, "comment's id")?;
            let o = broker.open_comment(agent, &id).await.map_err(err)?;
            broker.use_tab(agent, o.tab);
            Ok(opened(broker, &o))
        }
        "resolveComment" => {
            let id = text(0, "comment's id")?;
            let reply = text(1, "reply")?;
            broker.resolve_comment(agent, &id, &reply).map_err(err)?;
            Ok(Value::Null)
        }
        "addComment" => {
            let tab = serde_json::from_value::<TabId>(args.first().cloned().unwrap_or_default())
                .map_err(|e| format!("{op}: bad tab: {e}"))?;
            let node = NodeRef::from(text(1, "element's ref")?.as_str());
            let words = text(2, "comment")?;
            let c = broker
                .add_comment(agent, tab, node, &words)
                .await
                .map_err(err)?;
            Ok(json!({ "id": c.id }))
        }
        other => Err(format!("unknown op `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_comments::CommentStore;
    use tandem_core::comment::{ElementTarget, Size};
    use tandem_core::{CommentAuthor, NewComment};

    use super::*;

    fn store_with_one() -> (Broker, Arc<CommentStore>) {
        let store = Arc::new(CommentStore::in_memory());
        store
            .add(NewComment {
                url: "http://localhost:3000/cart?x=1".into(),
                title: "Cart".into(),
                text: "wrong total".into(),
                by: CommentAuthor::Human,
                target: ElementTarget {
                    role: "cell".into(),
                    name: "$42".into(),
                    css: "td.total".into(),
                    tag: "td".into(),
                    ..ElementTarget::default()
                },
                context: String::new(),
                viewport: Size {
                    width: 1280,
                    height: 800,
                },
                screenshot: None,
            })
            .unwrap();
        (Broker::new().with_comments(Arc::clone(&store)), store)
    }

    #[tokio::test]
    async fn the_list_is_one_short_line_each() {
        let (b, _) = store_with_one();
        let list = dispatch(&b, AgentId::new(), "comments", &[]).await.unwrap();
        assert_eq!(
            list,
            json!([{
                "id": "c1",
                "page": "localhost:3000/cart",
                "text": "wrong total",
                "element": "cell \"$42\"",
                "state": "open",
            }])
        );
        let none = dispatch(
            &b,
            AgentId::new(),
            "comments",
            &[json!({ "site": "shop.example" })],
        )
        .await
        .unwrap();
        assert_eq!(none, json!([]));
        let bad = dispatch(
            &b,
            AgentId::new(),
            "comments",
            &[json!({ "state": "closed" })],
        )
        .await;
        assert!(bad.unwrap_err().contains("\"open\" or \"all\""));
    }

    #[tokio::test]
    async fn resolving_needs_a_reply() {
        let (b, store) = store_with_one();
        let agent = AgentId::new();
        let missing = dispatch(&b, agent, "resolveComment", &[json!("c1")]).await;
        assert!(missing.unwrap_err().contains("reply"));
        dispatch(
            &b,
            agent,
            "resolveComment",
            &[json!("c1"), json!("Fixed the sum")],
        )
        .await
        .unwrap();
        assert_eq!(store.get("c1").unwrap().state, CommentState::Done);
        let list = dispatch(&b, agent, "comments", &[json!({ "state": "all" })])
            .await
            .unwrap();
        assert_eq!(list[0]["reply"], "Fixed the sum");
    }
}
