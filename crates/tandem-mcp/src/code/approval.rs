//! Holds a run's result until the human answers what it asked them to approve, so the
//! agent gets the answer in the same call and carries on. See ADR 0065.

use std::time::Duration;

use rmcp::RoleServer;
use rmcp::model::ProgressNotificationParam;
use rmcp::service::RequestContext;
use serde_json::{Map, Value, json};
use tandem_broker::{Answers, Broker};
use tandem_core::AgentId;

/// The longest a run waits for the human before it returns without an answer.
const LIMIT: Duration = Duration::from_secs(10 * 60);

/// How often the client hears the call is still alive while it waits, so its
/// request timeout starts again.
const BEAT: Duration = Duration::from_secs(10);

/// Waits for the human to answer what the agent's tabs hold, and adds what they chose
/// to `extra` under `approval`. Adds nothing when nothing waits.
pub(crate) async fn wait(
    broker: &Broker,
    agent: AgentId,
    context: &RequestContext<RoleServer>,
    extra: &mut Map<String, Value>,
) {
    if broker.awaiting_approval(agent).is_empty() {
        return;
    }
    let answers = broker.wait_for_answers(agent, LIMIT);
    tokio::pin!(answers);
    let token = context.meta.get_progress_token();
    let mut beats = tokio::time::interval(BEAT);
    beats.tick().await;
    let mut beat = 0_u32;
    let answers = loop {
        tokio::select! {
            answers = &mut answers => break answers,
            () = context.ct.cancelled() => return,
            _ = beats.tick() => {
                let Some(token) = token.clone() else { continue };
                beat += 1;
                let mut progress = ProgressNotificationParam::new(token, f64::from(beat));
                progress.message = Some("waiting for the human to approve".to_owned());
                if let Err(error) = context.peer.notify_progress(progress).await {
                    tracing::debug!(%error, "could not send progress");
                }
            }
        }
    };
    if let Some(value) = render(&answers) {
        extra.insert("approval".into(), value);
    }
}

/// What the agent reads under `approval`.
fn render(answers: &Answers) -> Option<Value> {
    if answers.is_empty() {
        return None;
    }
    let mut out = Map::new();
    if !answers.answered.is_empty() {
        out.insert("answered".into(), json!(answers.answered));
    }
    if !answers.waiting.is_empty() {
        out.insert("still_waiting".into(), json!(answers.waiting));
        out.insert(
            "next".into(),
            json!(
                "The human has not answered yet. Tell the user what waits for them, then \
                 check listTabs once they say they answered"
            ),
        );
    }
    Some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_waited_on_adds_nothing() {
        assert_eq!(render(&Answers::default()), None);
    }

    #[test]
    fn answers_and_what_still_waits_are_told() {
        let answers = Answers {
            answered: vec!["the human allowed click \"Send\", and it ran".into()],
            waiting: vec!["click \"Pay\"".into()],
        };
        let value = render(&answers).unwrap();
        assert_eq!(value["answered"][0], answers.answered[0]);
        assert_eq!(value["still_waiting"][0], "click \"Pay\"");
        assert!(value["next"].is_string());
    }
}
