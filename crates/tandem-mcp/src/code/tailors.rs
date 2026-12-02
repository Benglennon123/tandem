//! `previewTailor`, `proposeTailor` and `listTailors`: an agent tries a tailor on its
//! tab, hands it to the human for review, and reads a page's tailors. See
//! `docs/adr/0052-tailors-fit-a-site-to-you.md`.

use serde_json::{Value, json};
use tandem_broker::{Broker, TailorDraft, TailorProposal};
use tandem_core::{AgentId, TabId};
use tandem_tailors::{Tailor, lint};

/// One tailor as a script reads it: the code the human sees, waiting or not.
fn view(tailor: &Tailor) -> Value {
    let body = tailor.body();
    json!({
        "id": tailor.id,
        "name": tailor.name(),
        "sites": body.map(|b| b.sites.iter().map(ToString::to_string).collect::<Vec<_>>()),
        "css": body.map(|b| b.css.as_str()),
        "js": body.and_then(|b| b.js.as_deref()),
        "run_at": body.map(|b| b.run_at),
        "on": tailor.active().is_some(),
        "waiting": tailor.is_waiting(),
    })
}

/// Runs one of the tailor ops for `agent`. `args[0]` is the tab, filled in already.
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
    let bad = |what: &str, e: serde_json::Error| format!("{op}: bad {what}: {e}");
    let tab = serde_json::from_value::<TabId>(args.first().cloned().unwrap_or_default())
        .map_err(|e| bad("tab", e))?;
    let second = args.get(1).cloned().unwrap_or(Value::Null);
    match op {
        "previewTailor" => {
            let draft = serde_json::from_value::<Option<TailorDraft>>(second)
                .map_err(|e| bad("tailor", e))?;
            let errors = broker
                .preview_tailor(agent, tab, draft)
                .await
                .map_err(err)?;
            Ok(json!(errors))
        }
        "proposeTailor" => {
            let proposal =
                serde_json::from_value::<TailorProposal>(second).map_err(|e| bad("tailor", e))?;
            let tailor = broker.propose_tailor(agent, tab, proposal).map_err(err)?;
            let flags: Vec<String> = tailor
                .body()
                .map(lint)
                .unwrap_or_default()
                .iter()
                .map(|f| format!("{} line {}: {}", f.part, f.line, f.what))
                .collect();
            Ok(json!({ "id": tailor.id, "flags": flags }))
        }
        "listTailors" => {
            let url = match second {
                Value::String(url) => url,
                Value::Null => broker
                    .tabs(agent)
                    .into_iter()
                    .find(|t| t.id == tab)
                    .and_then(|t| t.url)
                    .map(String::from)
                    .ok_or_else(|| format!("{op}: the tab has no page yet. Pass a URL"))?,
                _ => return Err(format!("{op}: bad url: expected a string")),
            };
            let tailors = broker.tailors_for(&url).map_err(err)?;
            Ok(Value::Array(tailors.iter().map(view).collect()))
        }
        other => Err(format!("unknown op `{other}`")),
    }
}
