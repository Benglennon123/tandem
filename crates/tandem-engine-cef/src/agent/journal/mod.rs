//! An agent page's journal: its console messages and finished requests, kept in
//! bounded buffers from the first time an agent drives the page, and read back as
//! `tandem.logs` asks. See ADR 0058.
//!
//! Console messages come from CEF's display handler, which sees every frame's
//! console without the DevTools `Runtime` domain. Turning `Runtime` on would let a
//! page tell it is being driven. Requests come from the `Network` events agent pages
//! already turn on to tell when a page settles.
//!
//! While the human has the tab, and until it is cleared for the agent again, nothing
//! is kept but where the page is. See ADR 0073.
//!
//! Every entry takes the next number in one sequence, so "since the last load" and
//! "since the last read" are both a number to start after. Pure, so its tests run in
//! every build.

mod lines;
mod network;

use std::collections::{HashMap, VecDeque};

use serde_json::Value;
use tandem_core::devlog::{DevLog, DevLogQuery, Since};
use url::Url;

/// The most console messages kept. The oldest go first.
const MAX_CONSOLE: usize = 500;

/// The most finished requests kept. The oldest go first.
const MAX_REQUESTS: usize = 500;

/// How serious a console message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    /// `console.debug`.
    Debug,
    /// `console.log` and `console.info`.
    Info,
    /// `console.warn`, and Chromium's own warnings.
    Warning,
    /// `console.error`, uncaught exceptions and Chromium's own errors, such as a
    /// failed load or a CORS refusal.
    Error,
}

/// One console message, and how many times in a row it came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Console {
    seq: u64,
    level: Level,
    text: String,
    source: String,
    line: u32,
    times: u32,
}

impl Console {
    /// A message from the page's console. `source` is the script's URL, and `line`
    /// its line, 0 when unknown.
    pub(crate) fn new(level: Level, text: String, source: String, line: u32) -> Self {
        Self {
            seq: 0,
            level,
            text,
            source,
            line,
            times: 1,
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.level == other.level
            && self.text == other.text
            && self.source == other.source
            && self.line == other.line
    }
}

/// How a request ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    /// A response, with its HTTP status.
    Status(u16),
    /// No response, with Chromium's reason.
    Failed(String),
    /// Chromium or the ad blocker stopped it, with the reason.
    Blocked(String),
    /// The page or a navigation canceled it.
    Canceled,
}

impl Outcome {
    /// What an agent hears about by default.
    fn went_wrong(&self) -> bool {
        match self {
            Self::Status(status) => *status >= 400,
            Self::Failed(_) => true,
            Self::Blocked(reason) => reason != "ad blocker",
            Self::Canceled => false,
        }
    }
}

/// One finished request, and how many times in a row it ended the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Request {
    seq: u64,
    method: String,
    url: String,
    kind: String,
    outcome: Outcome,
    ms: Option<u64>,
    bytes: Option<u64>,
    times: u32,
}

impl Request {
    /// What an agent hears about by default. Chromium's own look for a site icon is
    /// not the page's request, and a missing one is no error of the page.
    fn went_wrong(&self) -> bool {
        let favicon = self.kind == "other" && self.url.ends_with("/favicon.ico");
        self.outcome.went_wrong() && !favicon
    }

    fn same(&self, other: &Self) -> bool {
        self.method == other.method && self.url == other.url && self.outcome == other.outcome
    }
}

/// An agent page's console messages and requests.
#[derive(Debug, Default)]
pub(crate) struct Journal {
    seq: u64,
    console: VecDeque<Console>,
    requests: VecDeque<Request>,
    pending: HashMap<(Option<String>, String), network::Pending>,
    /// The main frame's DevTools ID, once a navigation named it.
    main_frame: Option<String>,
    /// The main frame's document, which URLs shorten against.
    page: Option<Url>,
    /// The sequence number when the main frame last started a document.
    load_at: u64,
    /// The sequence number at the agent's last read.
    read_at: u64,
    /// The sequence number when the human last had the tab, if they did.
    human_at: Option<u64>,
}

impl Journal {
    fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Keeps one console message. The same message again in a row counts up instead.
    pub(crate) fn console(&mut self, mut message: Console) {
        let seq = self.next();
        if let Some(last) = self.console.back_mut().filter(|l| l.same(&message)) {
            last.times = last.times.saturating_add(1);
            last.seq = seq;
            return;
        }
        message.seq = seq;
        self.console.push_back(message);
        if self.console.len() > MAX_CONSOLE {
            self.console.pop_front();
        }
    }

    fn push_request(&mut self, request: Request) {
        if let Some(last) = self.requests.back_mut().filter(|l| l.same(&request)) {
            last.times = last.times.saturating_add(1);
            last.seq = request.seq;
            return;
        }
        self.requests.push_back(request);
        if self.requests.len() > MAX_REQUESTS {
            self.requests.pop_front();
        }
    }

    /// The main frame started a new document at `url`.
    fn load_started(&mut self, url: &str) {
        self.load_at = self.seq;
        self.page = Url::parse(url).ok().or_else(|| self.page.take());
    }

    /// Feeds one DevTools event from while the page was the human's. Keeps none of it,
    /// and forgets the requests in flight, whose end would fall in that time. A new
    /// document still starts the agent's next "since the last load".
    pub(crate) fn skip(&mut self, method: &str, params: &Value, session: Option<&str>) {
        self.pending.clear();
        if method == "Page.frameNavigated" && session.is_none() {
            self.apply(method, params, session);
            if params.pointer("/frame/parentId").is_none() {
                self.load_at = self.seq;
            }
        }
        self.skipped();
    }

    /// Something happened while the page was the human's, and was not kept.
    pub(crate) fn skipped(&mut self) {
        if self.human_at != Some(self.seq) {
            self.human_at = Some(self.next());
        }
    }

    /// Feeds one DevTools event. Only `Network` events and the main frame's
    /// navigations count.
    pub(crate) fn apply(&mut self, method: &str, params: &Value, session: Option<&str>) {
        if method == "Page.frameNavigated" && session.is_none() {
            let frame = params.get("frame");
            let parent = frame.and_then(|f| f.get("parentId"));
            if parent.is_none() {
                let id = frame.and_then(|f| f.get("id")).and_then(Value::as_str);
                self.main_frame = id.map(str::to_owned).or_else(|| self.main_frame.take());
                let url = frame.and_then(|f| f.get("url")).and_then(Value::as_str);
                if let Some(url) = url.and_then(|u| Url::parse(u).ok()) {
                    self.page = Some(url);
                }
            }
        } else if method.starts_with("Network.") {
            self.network(method, params, session);
        }
    }

    /// Reads what `query` asks for, and remembers the read for the next
    /// [`Since::Last`].
    pub(crate) fn read(&mut self, query: &DevLogQuery) -> DevLog {
        let from = match query.since {
            Since::Load => self.load_at,
            Since::Last => self.read_at,
        };
        self.read_at = self.seq;
        let page = self.page.as_ref();
        let matching = query.matching.as_deref().map(str::to_lowercase);
        let kept = |line: &String| {
            matching
                .as_deref()
                .is_none_or(|m| line.to_lowercase().contains(m))
        };
        let console: Vec<String> = self
            .console
            .iter()
            .filter(|c| c.seq > from && (query.all || c.level == Level::Error))
            .map(|c| lines::console(c, page))
            .filter(kept)
            .collect();
        let recent = self.requests.iter().filter(|r| r.seq > from);
        let ad_blocked: u32 = recent
            .clone()
            .filter(|r| r.outcome == Outcome::Blocked("ad blocker".to_owned()))
            .map(|r| r.times)
            .sum();
        let network: Vec<String> = recent
            .filter(|r| query.all || r.went_wrong())
            .map(|r| lines::request(r, page))
            .filter(kept)
            .collect();
        let limit = query.limit();
        let mut note = Vec::new();
        let more = console.len().saturating_sub(limit) + network.len().saturating_sub(limit);
        if more > 0 {
            note.push(format!("{more} more lines. Raise limit or pass match"));
        }
        if !self.pending.is_empty() {
            let n = self.pending.len();
            let what = if n == 1 { "request" } else { "requests" };
            note.push(format!("{n} {what} still loading"));
        }
        if self.human_at.is_some_and(|at| at > from) {
            note.push("nothing kept while the human had the tab".to_owned());
        }
        if ad_blocked > 0 && !query.all {
            note.push(format!("{ad_blocked} blocked by the ad blocker"));
        }
        DevLog {
            console: console.into_iter().take(limit).collect(),
            network: network.into_iter().take(limit).collect(),
            note: (!note.is_empty()).then(|| note.join(". ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn error(text: &str) -> Console {
        Console::new(
            Level::Error,
            text.to_owned(),
            "http://localhost:3000/app.js".to_owned(),
            7,
        )
    }

    fn load(journal: &mut Journal, url: &str) {
        journal.apply(
            "Network.requestWillBeSent",
            &json!({ "requestId": url, "type": "Document", "frameId": "main", "timestamp": 1.0,
                     "request": { "url": url, "method": "GET" } }),
            None,
        );
        journal.apply(
            "Page.frameNavigated",
            &json!({ "frame": { "id": "main", "url": url } }),
            None,
        );
        journal.apply(
            "Network.responseReceived",
            &json!({ "requestId": url, "type": "Document", "response": { "status": 200 } }),
            None,
        );
        journal.apply(
            "Network.loadingFinished",
            &json!({ "requestId": url }),
            None,
        );
    }

    fn request(journal: &mut Journal, id: &str, url: &str, status: Option<u16>) {
        journal.apply(
            "Network.requestWillBeSent",
            &json!({ "requestId": id, "type": "Fetch", "frameId": "main", "timestamp": 2.0,
                     "request": { "url": url, "method": "GET" } }),
            None,
        );
        match status {
            Some(status) => {
                journal.apply(
                    "Network.responseReceived",
                    &json!({ "requestId": id, "type": "Fetch", "response": { "status": status } }),
                    None,
                );
                journal.apply(
                    "Network.loadingFinished",
                    &json!({ "requestId": id, "timestamp": 2.012, "encodedDataLength": 300 }),
                    None,
                );
            }
            None => journal.apply(
                "Network.loadingFailed",
                &json!({ "requestId": id, "timestamp": 2.003, "errorText": "net::ERR_CONNECTION_REFUSED" }),
                None,
            ),
        }
    }

    #[test]
    fn nothing_from_the_humans_time_is_kept() {
        let mut journal = Journal::default();
        load(&mut journal, "http://localhost:3000/");
        journal.console(error("before"));
        let sent = |id: &str, url: &str| {
            json!({ "requestId": id, "type": "Fetch", "frameId": "main", "timestamp": 2.0,
                    "request": { "url": url, "method": "GET" } })
        };
        let open = sent("open", "http://localhost:3000/open");
        journal.apply("Network.requestWillBeSent", &open, None);

        // The human has the tab: a request starts, and the agent's own one ends.
        let secret = sent("secret", "http://localhost:3000/?token=hunter2");
        journal.skip("Network.requestWillBeSent", &secret, None);
        journal.skipped();
        let end = |id: &str| json!({ "requestId": id, "errorText": "net::ERR_FAILED" });
        // Back to the agent: the human's request ends now.
        journal.apply("Network.loadingFailed", &end("secret"), None);
        journal.apply("Network.loadingFailed", &end("open"), None);
        journal.console(error("after"));

        let all = DevLogQuery {
            all: true,
            ..DevLogQuery::default()
        };
        let log = journal.read(&all);
        let text = format!("{log:?}");
        assert!(!text.contains("hunter2"), "{text}");
        assert!(text.contains("before") && text.contains("after"), "{text}");
        assert!(text.contains("while the human had the tab"), "{text}");
        // Said once, then only what came since.
        let again = journal.read(&DevLogQuery {
            since: Since::Last,
            ..all
        });
        assert_eq!(again.note, None);
    }

    #[test]
    fn a_page_the_human_went_to_starts_a_new_load() {
        let mut journal = Journal::default();
        load(&mut journal, "http://localhost:3000/");
        journal.console(error("old page"));
        let frame = json!({ "frame": { "id": "main", "url": "http://localhost:3000/next" } });
        journal.skip("Page.frameNavigated", &frame, None);
        journal.console(error("new page"));
        let log = journal.read(&DevLogQuery::default());
        assert_eq!(log.console.len(), 1, "{log:?}");
        assert!(log.console[0].contains("new page"));
    }

    #[test]
    fn by_default_only_what_went_wrong_since_the_load() {
        let mut journal = Journal::default();
        load(&mut journal, "http://localhost:3000/old");
        journal.console(error("from the old page"));
        load(&mut journal, "http://localhost:3000/");
        journal.console(Console::new(
            Level::Info,
            "hello".to_owned(),
            String::new(),
            0,
        ));
        journal.console(error("Uncaught TypeError: x is undefined"));
        request(&mut journal, "1", "http://localhost:3000/api/ok", Some(200));
        request(
            &mut journal,
            "2",
            "http://localhost:3000/api/user",
            Some(404),
        );
        request(&mut journal, "3", "http://localhost:9999/x", None);
        journal.apply(
            "Network.requestWillBeSent",
            &json!({ "requestId": "icon", "type": "Other",
                     "request": { "url": "http://localhost:3000/favicon.ico", "method": "GET" } }),
            None,
        );
        journal.apply(
            "Network.responseReceived",
            &json!({ "requestId": "icon", "response": { "status": 404 } }),
            None,
        );
        journal.apply(
            "Network.loadingFinished",
            &json!({ "requestId": "icon" }),
            None,
        );
        let log = journal.read(&DevLogQuery::default());
        assert_eq!(
            log.console,
            vec!["error: Uncaught TypeError: x is undefined (/app.js:7)"]
        );
        assert_eq!(
            log.network,
            vec![
                "404 GET /api/user (fetch, 12 ms, 300 B)",
                "failed GET localhost:9999/x: ERR_CONNECTION_REFUSED (fetch, 3 ms)",
            ]
        );
        assert_eq!(log.note, None);
        let all = journal.read(&DevLogQuery {
            all: true,
            ..DevLogQuery::default()
        });
        assert_eq!(all.console.len(), 2);
        // The document itself, the good fetch, the two that went wrong and the icon.
        assert_eq!(all.network.len(), 5, "{:?}", all.network);
        assert_eq!(all.network[0], "200 GET / (document)");
    }

    #[test]
    fn since_last_sees_only_what_is_new() {
        let mut journal = Journal::default();
        load(&mut journal, "http://localhost:3000/");
        journal.console(error("first"));
        let query = DevLogQuery {
            since: Since::Last,
            ..DevLogQuery::default()
        };
        assert_eq!(journal.read(&query).console.len(), 1);
        assert!(journal.read(&query).console.is_empty());
        journal.console(error("second"));
        assert_eq!(
            journal.read(&query).console,
            vec!["error: second (/app.js:7)"]
        );
    }

    #[test]
    fn repeats_count_up_and_a_limit_says_what_it_left_out() {
        let mut journal = Journal::default();
        load(&mut journal, "http://localhost:3000/");
        for _ in 0..3 {
            journal.console(error("tick"));
        }
        for i in 0..5 {
            journal.console(error(&format!("e{i}")));
        }
        let log = journal.read(&DevLogQuery {
            limit: Some(2),
            ..DevLogQuery::default()
        });
        assert_eq!(
            log.console,
            vec!["error: tick (/app.js:7) x3", "error: e0 (/app.js:7)"]
        );
        assert_eq!(
            log.note.as_deref(),
            Some("4 more lines. Raise limit or pass match")
        );
        let matched = journal.read(&DevLogQuery {
            matching: Some("E3".to_owned()),
            ..DevLogQuery::default()
        });
        assert_eq!(matched.console, vec!["error: e3 (/app.js:7)"]);
    }

    #[test]
    fn redirects_and_ad_blocks_and_loading_requests() {
        let mut journal = Journal::default();
        load(&mut journal, "http://localhost:3000/");
        journal.apply(
            "Network.requestWillBeSent",
            &json!({ "requestId": "r", "type": "Fetch", "request": { "url": "http://localhost:3000/a", "method": "POST" } }),
            None,
        );
        journal.apply(
            "Network.requestWillBeSent",
            &json!({ "requestId": "r", "type": "Fetch", "redirectResponse": { "status": 302 },
                     "request": { "url": "http://localhost:3000/b", "method": "GET" } }),
            None,
        );
        journal.apply(
            "Network.requestWillBeSent",
            &json!({ "requestId": "ad", "type": "Script", "request": { "url": "https://ads.test/a.js", "method": "GET" } }),
            None,
        );
        journal.apply(
            "Network.loadingFailed",
            &json!({ "requestId": "ad", "errorText": "net::ERR_BLOCKED_BY_CLIENT" }),
            None,
        );
        let log = journal.read(&DevLogQuery::default());
        assert!(log.network.is_empty(), "{:?}", log.network);
        assert_eq!(
            log.note.as_deref(),
            Some("1 request still loading. 1 blocked by the ad blocker")
        );
        let all = journal.read(&DevLogQuery {
            all: true,
            ..DevLogQuery::default()
        });
        assert_eq!(
            all.network,
            vec![
                "200 GET / (document)",
                "302 POST /a (fetch)",
                "blocked GET ads.test/a.js: ad blocker (script)"
            ]
        );
    }

    #[test]
    fn buffers_stay_bounded() {
        let mut journal = Journal::default();
        for i in 0..(MAX_CONSOLE + 10) {
            journal.console(error(&format!("e{i}")));
        }
        assert_eq!(journal.console.len(), MAX_CONSOLE);
        assert_eq!(
            journal.console.front().map(|c| c.text.as_str()),
            Some("e10")
        );
    }

    #[test]
    fn a_frame_document_is_not_a_load() {
        let mut journal = Journal::default();
        load(&mut journal, "http://localhost:3000/");
        journal.console(error("kept"));
        journal.apply(
            "Network.requestWillBeSent",
            &json!({ "requestId": "f", "type": "Document", "frameId": "child",
                     "request": { "url": "http://localhost:3000/frame", "method": "GET" } }),
            None,
        );
        assert_eq!(journal.read(&DevLogQuery::default()).console.len(), 1);
    }
}
