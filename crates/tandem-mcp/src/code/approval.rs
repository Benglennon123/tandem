//! Holds a run's result until the human answers what it asked them to approve, so the
//! agent gets the answer in the same call and carries on.

use std::time::Duration;

use rmcp::RoleServer;
use rmcp::model::ProgressNotificationParam;
use rmcp::service::RequestContext;
use serde_json::{Map, Value, json};
use tandem_broker::{Answers, Broker};
use tandem_core::{AgentId, TabId};

/// The longest a run waits for the human before it returns without an answer.
const LIMIT: Duration = Duration::from_secs(10 * 60);

/// How often the client hears the call is still alive while it waits, so its
/// request timeout starts again.
const BEAT: Duration = Duration::from_secs(10);

/// The agent's tabs that wait for the human before a run, to pass to [`wait`] after.
pub(crate) fn before(broker: &Broker, agent: AgentId) -> Vec<TabId> {
    broker.awaiting_approval(agent)
}

/// Waits for the human to answer what this run asked, and adds what they chose to
/// `extra` under `approval`. An ask left from an earlier call, in `before`, is told
/// without waiting again: that call already waited its limit, and every later call
/// would otherwise stall too. Adds nothing when nothing waits.
pub(crate) async fn wait(
    broker: &Broker,
    agent: AgentId,
    before: &[TabId],
    context: &RequestContext<RoleServer>,
    extra: &mut Map<String, Value>,
) {
    let (old, new): (Vec<TabId>, Vec<TabId>) = broker
        .awaiting_approval(agent)
        .into_iter()
        .partition(|tab| before.contains(tab));
    let mut answers = broker.wait_for_answers(old, Duration::ZERO).await;
    if !new.is_empty() {
        let Some(fresh) = wait_with_beats(broker, new, context).await else {
            return;
        };
        answers.answered.extend(fresh.answered);
        answers.waiting.extend(fresh.waiting);
    }
    if let Some(value) = render(&answers) {
        extra.insert("approval".into(), value);
    }
}

/// Waits up to [`LIMIT`] on `tabs`, telling the client the call is alive. `None` when
/// the client cancelled the call.
async fn wait_with_beats(
    broker: &Broker,
    tabs: Vec<TabId>,
    context: &RequestContext<RoleServer>,
) -> Option<Answers> {
    let answers = broker.wait_for_answers(tabs, LIMIT);
    tokio::pin!(answers);
    let token = context.meta.get_progress_token();
    let mut beats = tokio::time::interval(BEAT);
    beats.tick().await;
    let mut beat = 0_u32;
    loop {
        tokio::select! {
            answers = &mut answers => return Some(answers),
            () = context.ct.cancelled() => return None,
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
