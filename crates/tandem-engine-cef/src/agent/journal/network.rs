//! Reading DevTools `Network` events into the journal's requests.
//!
//! Only the method, URL, resource type, status, failure, timing and size are read.
//! Headers, cookies and bodies are never read, so they never reach an agent.

use serde_json::Value;

use super::{Journal, Outcome, Request};

/// The most requests in flight kept at once. Past it, new ones go unrecorded, so a
/// page that opens streams forever cannot grow the journal.
const MAX_PENDING: usize = 2000;

/// A request that started and has not finished.
#[derive(Debug, Clone)]
pub(super) struct Pending {
    method: String,
    url: String,
    kind: String,
    /// DevTools' monotonic clock, in seconds.
    started: Option<f64>,
    status: Option<u16>,
}

/// Chromium's request error made short: `net::ERR_FAILED` as `ERR_FAILED`.
fn short_error(text: &str) -> String {
    text.trim_start_matches("net::").to_owned()
}

/// Milliseconds between two DevTools timestamps.
fn millis(started: Option<f64>, ended: Option<f64>) -> Option<u64> {
    let ms = (ended? - started?) * 1000.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (ms.is_finite() && ms >= 0.0).then(|| ms.round() as u64)
}

fn str_at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter()
        .try_fold(value, |v, key| v.get(key))
        .and_then(Value::as_str)
}

fn status(response: &Value) -> Option<u16> {
    response
        .get("status")
        .and_then(Value::as_u64)
        .and_then(|s| u16::try_from(s).ok())
}

/// Chromium's resource type, as a script names it: `Fetch` as `fetch`, `XHR` as `xhr`.
fn kind(params: &Value) -> Option<String> {
    params
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
}

/// Why a failed request failed, from a `Network.loadingFailed` event.
fn failure(params: &Value) -> Outcome {
    if let Some(cors) = str_at(params, &["corsErrorStatus", "corsError"]) {
        return Outcome::Failed(format!("CORS {cors}"));
    }
    if let Some(reason) = params.get("blockedReason").and_then(Value::as_str) {
        return Outcome::Blocked(reason.to_owned());
    }
    let error = params
        .get("errorText")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if error.ends_with("ERR_BLOCKED_BY_CLIENT") {
        return Outcome::Blocked("ad blocker".to_owned());
    }
    if params.get("canceled").and_then(Value::as_bool) == Some(true)
        || error.ends_with("ERR_ABORTED")
    {
        return Outcome::Canceled;
    }
    Outcome::Failed(short_error(error))
}

impl Journal {
    /// Feeds one `Network` event, from the page or from one of its frames' sessions.
    pub(super) fn network(&mut self, method: &str, params: &Value, session: Option<&str>) {
        let Some(id) = params.get("requestId").and_then(Value::as_str) else {
            return;
        };
        let key = (session.map(str::to_owned), id.to_owned());
        let at = params.get("timestamp").and_then(Value::as_f64);
        match method {
            "Network.requestWillBeSent" => {
                // A redirect ends one leg and starts the next under the same ID.
                if let Some(redirect) = params.get("redirectResponse") {
                    if let Some(pending) = self.pending.remove(&key) {
                        let outcome = status(redirect).map_or(Outcome::Canceled, Outcome::Status);
                        self.finish(pending, outcome, at, None);
                    }
                } else if session.is_none() && kind(params).as_deref() == Some("document") {
                    let frame = params.get("frameId").and_then(Value::as_str);
                    if self.main_frame.is_none() || self.main_frame.as_deref() == frame {
                        let url = str_at(params, &["request", "url"]).unwrap_or_default();
                        self.load_started(url);
                    }
                }
                if self.pending.len() >= MAX_PENDING {
                    return;
                }
                let pending = Pending {
                    method: str_at(params, &["request", "method"])
                        .unwrap_or("GET")
                        .to_owned(),
                    url: str_at(params, &["request", "url"])
                        .unwrap_or_default()
                        .to_owned(),
                    kind: kind(params).unwrap_or_else(|| "other".to_owned()),
                    started: at,
                    status: None,
                };
                self.pending.insert(key, pending);
            }
            "Network.responseReceived" => {
                if let Some(pending) = self.pending.get_mut(&key) {
                    if let Some(response) = params.get("response") {
                        pending.status = status(response);
                    }
                    if let Some(kind) = kind(params) {
                        pending.kind = kind;
                    }
                }
            }
            "Network.loadingFinished" => {
                if let Some(pending) = self.pending.remove(&key) {
                    let bytes = params.get("encodedDataLength").and_then(Value::as_f64);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let bytes = bytes.filter(|b| *b >= 0.0).map(|b| b as u64);
                    // A response with no status, such as a file, counts as done.
                    let outcome = Outcome::Status(pending.status.unwrap_or(200));
                    self.finish(pending, outcome, at, bytes);
                }
            }
            "Network.loadingFailed" => {
                if let Some(pending) = self.pending.remove(&key) {
                    self.finish(pending, failure(params), at, None);
                }
            }
            _ => {}
        }
    }

    fn finish(&mut self, pending: Pending, outcome: Outcome, at: Option<f64>, bytes: Option<u64>) {
        let seq = self.next();
        self.push_request(Request {
            seq,
            method: pending.method,
            url: pending.url,
            kind: pending.kind,
            outcome,
            ms: millis(pending.started, at),
            bytes,
            times: 1,
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn failures_say_why() {
        assert_eq!(
            failure(&json!({ "errorText": "net::ERR_CONNECTION_REFUSED" })),
            Outcome::Failed("ERR_CONNECTION_REFUSED".to_owned())
        );
        assert_eq!(
            failure(
                &json!({ "errorText": "net::ERR_FAILED", "corsErrorStatus": { "corsError": "MissingAllowOriginHeader" } })
            ),
            Outcome::Failed("CORS MissingAllowOriginHeader".to_owned())
        );
        assert_eq!(
            failure(&json!({ "errorText": "", "blockedReason": "mixed-content" })),
            Outcome::Blocked("mixed-content".to_owned())
        );
        assert_eq!(
            failure(&json!({ "errorText": "net::ERR_BLOCKED_BY_CLIENT" })),
            Outcome::Blocked("ad blocker".to_owned())
        );
        assert_eq!(
            failure(&json!({ "errorText": "net::ERR_ABORTED", "canceled": true })),
            Outcome::Canceled
        );
    }

    #[test]
    fn timing_is_whole_milliseconds() {
        assert_eq!(millis(Some(1.0), Some(1.0126)), Some(13));
        assert_eq!(millis(None, Some(1.0)), None);
        assert_eq!(millis(Some(2.0), Some(1.0)), None);
    }
}
