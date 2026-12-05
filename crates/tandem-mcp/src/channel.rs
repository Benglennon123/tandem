//! Tells a connected agent about each new page comment the human writes, as a Claude
//! Code channel event. See ADR 0058.
//!
//! The server declares the experimental `claude/channel` capability while comments
//! are on, and sends `notifications/claude/channel` with the comment as its content.
//! Claude Code shows it to the model as a `<channel source="tandem">` message, but
//! only in a session started with `--dangerously-load-development-channels
//! server:tandem`, during the channels research preview. Other clients ignore a
//! notification they do not know, so it costs them nothing.

use rmcp::model::{CustomNotification, JsonObject, ServerNotification};
use rmcp::service::{Peer, RoleServer};
use serde_json::{Value, json};
use tandem_core::Comment;
use tokio::sync::broadcast;

/// The notification Claude Code reads as a channel event.
pub(crate) const METHOD: &str = "notifications/claude/channel";

/// The experimental capability that marks this server as a channel.
pub(crate) fn capability() -> rmcp::model::ExperimentalCapabilities {
    let mut map = rmcp::model::ExperimentalCapabilities::new();
    map.insert("claude/channel".to_owned(), JsonObject::new());
    map
}

/// The event for one new comment: what it says and where, and how to pick it up.
/// `meta` keys are letters, digits and underscores, as channels require.
pub(crate) fn event(comment: &Comment) -> Value {
    let page = comment
        .page
        .split_once("://")
        .map_or(comment.page.as_str(), |(_, rest)| rest);
    json!({
        "content": format!(
            "New tandem comment {} on {page}, on {}: {}\nPick it up with tandem.openComment(\"{}\") when the human asks you to fix tandem comments.",
            comment.id,
            comment.target.label(),
            comment.text,
            comment.id,
        ),
        "meta": { "comment_id": comment.id, "page": page },
    })
}

/// Sends each new comment to `peer` until the connection closes.
pub(crate) async fn tell(mut news: broadcast::Receiver<Comment>, peer: Peer<RoleServer>) {
    loop {
        let comment = match news.recv().await {
            Ok(comment) => comment,
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                tracing::debug!(missed, "channel fell behind on comments");
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        let notification = CustomNotification::new(METHOD, Some(event(&comment)));
        let sent = peer
            .send_notification(ServerNotification::CustomNotification(notification))
            .await;
        if let Err(error) = sent {
            tracing::debug!(%error, "agent gone, no more comment news");
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::comment::{ElementTarget, Size};
    use tandem_core::{CommentAuthor, CommentState};

    use super::*;

    #[test]
    fn an_event_names_the_comment_and_how_to_open_it() {
        let c = Comment {
            id: "c3".into(),
            url: "http://localhost:3000/cart?x".into(),
            page: "http://localhost:3000/cart".into(),
            title: String::new(),
            text: "wrong total".into(),
            by: CommentAuthor::Human,
            target: ElementTarget {
                role: "cell".into(),
                name: "$42".into(),
                ..ElementTarget::default()
            },
            context: String::new(),
            viewport: Size::default(),
            screenshot: None,
            state: CommentState::Open,
            reply: None,
            created_at: 0,
            updated_at: 0,
        };
        let e = event(&c);
        let content = e["content"].as_str().unwrap();
        assert!(
            content.starts_with(
                "New tandem comment c3 on localhost:3000/cart, on cell \"$42\": wrong total"
            ),
            "{content}"
        );
        assert!(content.contains("tandem.openComment(\"c3\")"));
        assert_eq!(e["meta"]["comment_id"], "c3");
        let keys_ok = e["meta"]
            .as_object()
            .unwrap()
            .keys()
            .all(|k| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        assert!(keys_ok);
        assert!(capability().contains_key("claude/channel"));
    }
}
