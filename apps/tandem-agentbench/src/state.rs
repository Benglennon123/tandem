//! What each run did, as the fixture server recorded it.
//!
//! Every run has its own state: a JSON object of facts that pages and server handlers
//! write by dotted key, plus an event log. Runs are keyed by [`RunId`], which is also the
//! first segment of every fixture URL, so concurrent runs never see each other's state.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{Map, Value, json};

/// The most runs kept in memory. The oldest is dropped past this.
const MAX_RUNS: usize = 512;
/// The most events kept per run.
const MAX_EVENTS: usize = 2000;
/// The most items a pushed list keeps.
const MAX_LIST: usize = 500;

/// A run's ID: 1 to 64 characters of lowercase ASCII letters, digits and `-`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RunId(String);

impl RunId {
    /// Checks and wraps a run ID. Returns `None` if it has other characters.
    pub fn parse(raw: &str) -> Option<Self> {
        let ok = !raw.is_empty()
            && raw.len() <= 64
            && raw
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        ok.then(|| Self(raw.to_owned()))
    }

    /// A new random run ID.
    pub fn random() -> Self {
        let id = uuid::Uuid::new_v4().simple().to_string();
        Self(id[..12].to_owned())
    }

    /// The ID as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The URL path prefix for this run's fixtures, such as `/r/abc`.
    pub fn base(&self) -> String {
        format!("/r/{}", self.0)
    }

    /// A short code derived from the ID, shown on pages that need a per-run secret.
    pub fn code(&self) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let mut hash = fnv1a(self.0.as_bytes());
        (0..6)
            .map(|_| {
                let c = ALPHABET[(hash % 32) as usize] as char;
                hash /= 32;
                c
            })
            .collect()
    }

    /// An eight digit member number derived from the ID.
    pub fn member_number(&self) -> String {
        let hash = fnv1a(format!("member:{}", self.0).as_bytes());
        format!("{:08}", hash % 100_000_000)
    }
}

impl std::fmt::Display for RunId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// FNV-1a, so derived codes stay the same across Rust releases.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// One thing that happened in a run.
#[derive(Debug, Clone, Serialize)]
pub struct Event {
    /// Milliseconds since the Unix epoch.
    pub at_ms: u64,
    /// What kind of event, such as `visit`, `record` or `submit`.
    pub kind: String,
    /// Event details.
    pub detail: Value,
}

/// The recorded state of one run.
#[derive(Debug, Clone)]
pub struct RunState {
    created: Instant,
    facts: Value,
    events: Vec<Event>,
}

impl RunState {
    fn new(id: &RunId) -> Self {
        let facts = json!({
            "run": { "id": id.as_str(), "code": id.code(), "member": id.member_number() }
        });
        Self {
            created: Instant::now(),
            facts,
            events: Vec::new(),
        }
    }

    /// All recorded facts, as one JSON object.
    pub fn facts(&self) -> &Value {
        &self.facts
    }

    /// The event log, oldest first.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// The fact at a dotted key, such as `shop.cart`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        get_path(&self.facts, key)
    }

    /// Sets the fact at a dotted key, creating objects on the way.
    pub fn set(&mut self, key: &str, value: Value) {
        *slot(&mut self.facts, key) = value;
    }

    /// Appends to the list at a dotted key. A missing or non-list value becomes a list.
    pub fn push(&mut self, key: &str, value: Value) {
        let target = slot(&mut self.facts, key);
        if !target.is_array() {
            *target = Value::Array(Vec::new());
        }
        if let Value::Array(items) = target
            && items.len() < MAX_LIST
        {
            items.push(value);
        }
    }

    /// Adds to the number at a dotted key. A missing or non-number value counts as 0.
    pub fn inc(&mut self, key: &str, by: f64) {
        let target = slot(&mut self.facts, key);
        let now = target.as_f64().unwrap_or(0.0) + by;
        *target = if now.fract() == 0.0 && now.abs() < 9e15 {
            json!(now as i64)
        } else {
            json!(now)
        };
    }

    /// Where the run's pages last were: the newest page visit, or the newest `location`
    /// a page recorded, such as after a `pushState`. A path below the run's base.
    pub fn last_location(&self) -> Option<String> {
        self.events.iter().rev().find_map(|event| {
            let detail = &event.detail;
            match event.kind.as_str() {
                "visit" => detail.get("path"),
                "record" if detail.get("key").and_then(Value::as_str) == Some("location") => {
                    detail.get("value")
                }
                _ => None,
            }
            .and_then(Value::as_str)
            .map(str::to_owned)
        })
    }

    /// Adds an event to the log.
    pub fn log(&mut self, kind: &str, detail: Value) {
        if self.events.len() >= MAX_EVENTS {
            return;
        }
        let at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.events.push(Event {
            at_ms,
            kind: kind.to_owned(),
            detail,
        });
    }
}

/// Reads a dotted key from a JSON value. Each part indexes an object, or a list by number.
pub fn get_path<'a>(root: &'a Value, key: &str) -> Option<&'a Value> {
    key.split('.')
        .filter(|part| !part.is_empty())
        .try_fold(root, |node, part| match node {
            Value::Object(map) => map.get(part),
            Value::Array(items) => part.parse::<usize>().ok().and_then(|i| items.get(i)),
            _ => None,
        })
}

/// The mutable slot at a dotted key, turning anything in the way into an object.
fn slot<'a>(root: &'a mut Value, key: &str) -> &'a mut Value {
    let mut node = root;
    for part in key.split('.').filter(|part| !part.is_empty()) {
        if !node.is_object() {
            *node = Value::Object(Map::new());
        }
        node = match node {
            Value::Object(map) => map.entry(part.to_owned()).or_insert(Value::Null),
            other => return other,
        };
    }
    node
}

/// Every run's state, shared by the server's handlers.
#[derive(Debug, Default)]
pub struct RunStore {
    runs: Mutex<HashMap<RunId, RunState>>,
}

impl RunStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<RunId, RunState>> {
        self.runs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Runs `f` on a run's state, creating the run on first use.
    pub fn with<T>(&self, id: &RunId, f: impl FnOnce(&mut RunState) -> T) -> T {
        let mut runs = self.lock();
        if !runs.contains_key(id) && runs.len() >= MAX_RUNS {
            let oldest = runs
                .iter()
                .min_by_key(|(_, run)| run.created)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                runs.remove(&oldest);
            }
        }
        let run = runs.entry(id.clone()).or_insert_with(|| RunState::new(id));
        f(run)
    }

    /// A copy of a run's state, if the run exists.
    pub fn snapshot(&self, id: &RunId) -> Option<RunState> {
        self.lock().get(id).cloned()
    }

    /// Forgets a run. Returns whether it existed.
    pub fn remove(&self, id: &RunId) -> bool {
        self.lock().remove(id).is_some()
    }

    /// Records a page visit: the path below the run's base, with its query.
    pub fn visit(&self, id: &RunId, path: &str) {
        self.with(id, |run| {
            run.push("visits", json!(path));
            run.log("visit", json!({ "path": path }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> RunId {
        RunId::parse("test-1").unwrap()
    }

    #[test]
    fn run_ids_are_checked() {
        assert!(RunId::parse("abc-123").is_some());
        assert!(RunId::parse("").is_none());
        assert!(RunId::parse("ABC").is_none());
        assert!(RunId::parse("a/b").is_none());
        assert!(RunId::parse(&"a".repeat(65)).is_none());
        assert_eq!(RunId::random().as_str().len(), 12);
    }

    #[test]
    fn derived_codes_are_stable_and_distinct() {
        let a = RunId::parse("a").unwrap();
        let b = RunId::parse("b").unwrap();
        assert_eq!(a.code(), RunId::parse("a").unwrap().code());
        assert_ne!(a.code(), b.code());
        assert_eq!(a.code().len(), 6);
        assert_eq!(a.member_number().len(), 8);
    }

    #[test]
    fn set_push_and_inc_by_dotted_key() {
        let mut state = RunState::new(&run());
        state.set("shop.filters.color", json!("red"));
        state.push("shop.opened", json!("a"));
        state.push("shop.opened", json!("b"));
        state.inc("clicks", 1.0);
        state.inc("clicks", 2.0);
        assert_eq!(state.get("shop.filters.color"), Some(&json!("red")));
        assert_eq!(state.get("shop.opened.1"), Some(&json!("b")));
        assert_eq!(state.get("clicks"), Some(&json!(3)));
        assert_eq!(state.get("run.id"), Some(&json!("test-1")));
    }

    #[test]
    fn set_replaces_scalars_in_the_way() {
        let mut state = RunState::new(&run());
        state.set("a", json!(1));
        state.set("a.b", json!(2));
        assert_eq!(state.get("a.b"), Some(&json!(2)));
    }

    #[test]
    fn runs_are_isolated() {
        let store = RunStore::new();
        let a = RunId::parse("a").unwrap();
        let b = RunId::parse("b").unwrap();
        store.with(&a, |run| run.set("x", json!(1)));
        store.visit(&b, "/nav/");
        assert_eq!(store.snapshot(&a).unwrap().get("x"), Some(&json!(1)));
        assert_eq!(store.snapshot(&b).unwrap().get("x"), None);
        assert_eq!(store.snapshot(&b).unwrap().events().len(), 1);
        assert!(store.remove(&a));
        assert!(store.snapshot(&a).is_none());
    }

    #[test]
    fn last_location_takes_the_newest_visit_or_recorded_location() {
        let store = RunStore::new();
        let id = run();
        store.visit(&id, "/spa/app/");
        store.with(&id, |r| {
            r.log("record", json!({ "key": "other", "value": "/x" }))
        });
        assert_eq!(
            store.snapshot(&id).unwrap().last_location().as_deref(),
            Some("/spa/app/")
        );
        store.with(&id, |r| {
            r.log(
                "record",
                json!({ "key": "location", "value": "/spa/app/projects" }),
            )
        });
        assert_eq!(
            store.snapshot(&id).unwrap().last_location().as_deref(),
            Some("/spa/app/projects")
        );
    }
}
