//! Where one traced visit's wait went, from the navigation to the largest
//! paint: the document's request, the network calls the page waited on, and
//! the page's main thread by kind of work. Every millisecond of the window
//! lands in exactly one part. Pure, so it is tested without a browser.
//!
//! The main thread's busy time is split by what each task's innermost known
//! event was: boot JS running, compiling it, style, layout and paint, GC, or
//! the rest. Its idle time goes to what the page was waiting for. Until the
//! document's last byte that is the document, in its phases from Navigation
//! Timing, since the document request starts in the browser process before the
//! renderer exists. After it, a data call in flight (a fetch or XHR, by its
//! initiator), then a script, then anything else, then nothing: the rest. Requests come from the trace's own
//! resource events, since Resource Timing stops at 250 entries.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::visit::Nav;

/// What the trace records.
pub(crate) const CATEGORIES: &[&str] = &[
    "devtools.timeline",
    "disabled-by-default-v8.compile",
    "v8",
    "v8.execute",
    "blink.user_timing",
    "loading",
    "toplevel",
];

/// A kind of main thread work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    /// Running the page's scripts.
    Script,
    /// Parsing and compiling them, or reading their code cache.
    Compile,
    /// Style.
    Style,
    /// Layout and paint.
    LayoutPaint,
    /// Garbage collection.
    Gc,
    /// Anything else known: HTML parsing, images, fonts.
    Rest,
}

/// What one trace event says, kept small: a trace holds millions.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Detail {
    /// A slice of work: its kind if its name is known.
    Slice(Option<Work>),
    /// A document starting to load: its address and whether in the main frame.
    Navigation { url: String, main: bool },
    /// A request going out: its ID and resource type.
    Send { id: String, kind: String },
    /// A request done.
    Finish { id: String },
}

/// One trace event.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Event {
    /// `X` complete, `B` begin, `E` end, or `I` for the rest.
    pub(crate) ph: u8,
    /// When, and how long, in µs.
    pub(crate) ts: f64,
    pub(crate) dur: f64,
    /// Process and thread.
    pub(crate) pid: i64,
    pub(crate) tid: i64,
    /// What it says.
    pub(crate) detail: Detail,
}

impl Event {
    /// The event a raw trace event says, if it is one the breakdown reads.
    pub(crate) fn from_trace(v: &Value) -> Option<Event> {
        let ph = *v["ph"].as_str()?.as_bytes().first()?;
        let name = v["name"].as_str().unwrap_or_default();
        let data = &v["args"]["data"];
        let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
        let detail = match name {
            "navigationStart" => Detail::Navigation {
                url: text("documentLoaderURL"),
                main: data["isLoadingMainFrame"].as_bool() == Some(true),
            },
            "ResourceSendRequest" => Detail::Send {
                id: text("requestId"),
                // A fetch or XHR is resource type `Other`. Its initiator says
                // which it was.
                kind: match data["initiator"]["fetchType"].as_str() {
                    Some("fetch" | "xmlhttprequest") => "Fetch".to_owned(),
                    _ => text("resourceType"),
                },
            },
            "ResourceFinish" => Detail::Finish {
                id: text("requestId"),
            },
            _ if matches!(ph, b'X' | b'B' | b'E') => Detail::Slice(work(name)),
            _ => return None,
        };
        Some(Event {
            ph: if matches!(ph, b'X' | b'B' | b'E') {
                ph
            } else {
                b'I'
            },
            ts: v["ts"].as_f64()?,
            dur: v["dur"].as_f64().unwrap_or_default(),
            pid: v["pid"].as_i64().unwrap_or_default(),
            tid: v["tid"].as_i64().unwrap_or_default(),
            detail,
        })
    }
}

/// The kind of work a slice's name says, if known.
fn work(name: &str) -> Option<Work> {
    Some(match name {
        "FunctionCall"
        | "EvaluateScript"
        | "v8.callFunction"
        | "v8.run"
        | "v8.evaluateModule"
        | "RunMicrotasks"
        | "v8.runMicrotasks"
        | "TimerFire"
        | "FireAnimationFrame"
        | "EventDispatch"
        | "XHRReadyStateChange"
        | "XHRLoad"
        | "FireIdleCallback"
        | "v8.newInstance"
        | "v8.callAsConstructor"
        | "HandlePostMessage"
        | "V8.Execute"
        | "ExecuteScript"
        | "V8Console::runTask"
        | "ScheduledAction::Execute" => Work::Script,
        "v8.compile"
        | "V8.CompileCode"
        | "V8.ParseFunction"
        | "V8.CompileIgnition"
        | "V8.CompileIgnitionFinalization"
        | "V8.CompileScript"
        | "V8.ParseProgram"
        | "V8.PreParse"
        | "v8.compileModule"
        | "V8.CompileLazy"
        | "V8.CompileEval"
        | "V8.CompileStreamedScript"
        | "V8.CompileFinalizeBackgroundCompileTask"
        | "v8.produceCache"
        | "v8.consumeCache"
        | "v8.produceModuleCache"
        | "V8.CodeCacheDeserialize"
        | "V8.CompileDeserialize"
        | "V8.DeserializeContext" => Work::Compile,
        "MinorGC" | "MajorGC" | "GCEvent" => Work::Gc,
        "UpdateLayoutTree"
        | "RecalculateStyles"
        | "ParseAuthorStyleSheet"
        | "Document::updateStyle"
        | "Document::recalcStyle"
        | "StyleEngine::UpdateActiveStyle"
        | "StyleEngine::RebuildStyleResolver"
        | "CSSParserImpl::parseStyleSheet" => Work::Style,
        "Layout"
        | "LocalFrameView::layout"
        | "LocalFrameView::performLayout"
        | "Paint"
        | "PrePaint"
        | "Layerize"
        | "UpdateLayerTree"
        | "CompositeLayers"
        | "Commit"
        | "PaintImage"
        | "IntersectionObserverController::computeIntersections" => Work::LayoutPaint,
        "ParseHTML"
        | "HTMLDocumentParser::PumpTokenizer"
        | "Decode Image"
        | "ImageDecodeTask"
        | "FontCache::GetFontPlatformData" => Work::Rest,
        _ if name.starts_with("V8.GC")
            || name.starts_with("BlinkGC")
            || name.starts_with("CppGC") =>
        {
            Work::Gc
        }
        _ if name.starts_with("V8.Compile") || name.starts_with("V8.Parse") => Work::Compile,
        _ => return None,
    })
}

/// Where a visit's wait went, in ms. The parts add up to `window_ms`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Breakdown {
    /// From the first navigation to the largest paint.
    pub(crate) window_ms: f64,
    /// Redirects, in the page or by the server, and the browser's own start.
    pub(crate) redirect_ms: f64,
    /// Opening the document's connection.
    pub(crate) connect_ms: f64,
    /// The request out to the document's first byte: the server's time.
    pub(crate) server_ms: f64,
    /// The document's first byte to its last, as the server renders it.
    pub(crate) body_ms: f64,
    /// Waiting on a fetch or XHR: data calls.
    pub(crate) data_ms: f64,
    /// Waiting on a script, from the network or the disk cache.
    pub(crate) scripts_ms: f64,
    /// Waiting on anything else.
    pub(crate) other_net_ms: f64,
    /// The main thread running the app's JS.
    pub(crate) boot_js_ms: f64,
    /// The main thread parsing and compiling JS, or reading its code cache.
    pub(crate) compile_ms: f64,
    /// Style.
    pub(crate) style_ms: f64,
    /// Layout and paint.
    pub(crate) layout_paint_ms: f64,
    /// Garbage collection.
    pub(crate) gc_ms: f64,
    /// Other main thread work, and idle time with nothing in flight.
    pub(crate) rest_ms: f64,
    /// Main-frame documents after the first: redirects in the page.
    pub(crate) page_redirects: usize,
    /// The renderer the page loaded in, to tell a fresh one.
    #[serde(skip)]
    pub(crate) renderer: i64,
}

impl Breakdown {
    /// Every part, named, in order.
    pub(crate) fn parts(&self) -> [(&'static str, f64); 13] {
        [
            ("redirect", self.redirect_ms),
            ("connect", self.connect_ms),
            ("server", self.server_ms),
            ("body", self.body_ms),
            ("data calls", self.data_ms),
            ("scripts", self.scripts_ms),
            ("other network", self.other_net_ms),
            ("boot JS", self.boot_js_ms),
            ("compile", self.compile_ms),
            ("style", self.style_ms),
            ("layout and paint", self.layout_paint_ms),
            ("GC", self.gc_ms),
            ("rest", self.rest_ms),
        ]
    }
}

/// A span in µs.
type Span = (f64, f64);

/// The breakdown of a visit from its trace `events`, the final document's
/// navigation timing `nav`, and its largest paint `lcp_ms` after that
/// document started. `None` if the trace holds no main-frame navigation.
pub(crate) fn of(events: &[Event], nav: &Nav, lcp_ms: f64) -> Option<Breakdown> {
    let mut navs: Vec<&Event> = events
        .iter()
        .filter(|e| {
            matches!(&e.detail, Detail::Navigation { url, main: true } if url.starts_with("http"))
        })
        .collect();
    navs.sort_by(|a, b| a.ts.total_cmp(&b.ts));
    let (first, last) = (navs.first()?, navs.last()?);
    let (t0, tn) = (first.ts, last.ts);
    let (pid, tid) = (last.pid, last.tid);
    let hi = tn + lcp_ms * 1000.0;
    let lo = t0;
    if hi <= lo {
        return None;
    }
    let mut b = Breakdown {
        window_ms: (hi - lo) / 1000.0,
        page_redirects: navs.len() - 1,
        renderer: pid,
        ..Breakdown::default()
    };
    // The main thread: self time by kind, and its tasks.
    let slices = main_slices(events, pid, tid);
    let tasks = self_times(&slices, lo, hi, &mut b);
    // Idle time: the window less the tasks.
    let idle = gaps(&tasks, lo, hi);
    let us = |ms: f64| tn + ms * 1000.0;
    let dns = nav.dns_start.max(nav.fetch_start);
    let connected = nav.connect_end.max(dns);
    let first_byte = nav.response_start.max(connected);
    let doc_end = nav.response_end.max(first_byte);
    let phases = [
        (lo, us(dns)),
        (us(dns), us(connected)),
        (us(connected), us(first_byte)),
        (us(first_byte), us(doc_end)),
    ];
    let requests = requests(events, pid, hi);
    for &(a, z) in &idle {
        for (i, &(pa, pz)) in phases.iter().enumerate() {
            let part = overlap((a, z), (pa, pz)) / 1000.0;
            match i {
                0 => b.redirect_ms += part,
                1 => b.connect_ms += part,
                2 => b.server_ms += part,
                _ => b.body_ms += part,
            }
        }
        let after = (a.max(us(doc_end)), z);
        if after.1 > after.0 {
            waiting(after, &requests, &mut b);
        }
    }
    Some(b)
}

/// The main thread's slices, as start, end and kind, B/E pairs joined.
fn main_slices(events: &[Event], pid: i64, tid: i64) -> Vec<(f64, f64, Option<Work>)> {
    let mut mine: Vec<&Event> = events
        .iter()
        .filter(|e| e.pid == pid && e.tid == tid && matches!(e.detail, Detail::Slice(_)))
        .collect();
    mine.sort_by(|a, b| a.ts.total_cmp(&b.ts));
    let mut out = Vec::new();
    let mut open: Vec<&Event> = Vec::new();
    for e in mine {
        let Detail::Slice(kind) = e.detail else {
            continue;
        };
        match e.ph {
            b'X' if e.dur > 0.0 => out.push((e.ts, e.ts + e.dur, kind)),
            b'B' => open.push(e),
            b'E' => {
                if let Some(begin) = open.pop()
                    && let Detail::Slice(kind) = begin.detail
                {
                    out.push((begin.ts, e.ts, kind));
                }
            }
            _ => {}
        }
    }
    // Parents first: earlier start, then longer.
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)));
    out
}

/// Adds each slice's own time inside `lo..hi` to its kind, a slice of unknown
/// kind taking its parent's. Returns the top-level tasks.
fn self_times(
    slices: &[(f64, f64, Option<Work>)],
    lo: f64,
    hi: f64,
    b: &mut Breakdown,
) -> Vec<Span> {
    let mut tasks = Vec::new();
    // Open slices: end, kind, and the clipped time its children took.
    let mut stack: Vec<(f64, Option<Work>, f64, f64)> = Vec::new();
    let close = |stack: &mut Vec<(f64, Option<Work>, f64, f64)>, upto: f64, b: &mut Breakdown| {
        while stack.last().is_some_and(|s| s.0 <= upto) {
            if let Some((_, kind, own, children)) = stack.pop() {
                add(b, kind, (own - children).max(0.0));
                if let Some(parent) = stack.last_mut() {
                    parent.3 += own;
                }
            }
        }
    };
    for &(start, end, kind) in slices {
        close(&mut stack, start, b);
        // A slice that outlasts its parent is cut to it.
        let end = stack.last().map_or(end, |p| end.min(p.0));
        let kind = kind.or_else(|| stack.last().and_then(|p| p.1));
        if stack.is_empty() {
            tasks.push((start, end));
        }
        stack.push((end, kind, overlap((start, end), (lo, hi)), 0.0));
    }
    close(&mut stack, f64::INFINITY, b);
    tasks
}

fn add(b: &mut Breakdown, kind: Option<Work>, us: f64) {
    let ms = us / 1000.0;
    match kind {
        Some(Work::Script) => b.boot_js_ms += ms,
        Some(Work::Compile) => b.compile_ms += ms,
        Some(Work::Style) => b.style_ms += ms,
        Some(Work::LayoutPaint) => b.layout_paint_ms += ms,
        Some(Work::Gc) => b.gc_ms += ms,
        Some(Work::Rest) | None => b.rest_ms += ms,
    }
}

/// The time `a` and `b` share.
fn overlap(a: Span, b: Span) -> f64 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0.0)
}

/// The parts of `lo..hi` no span covers.
fn gaps(spans: &[Span], lo: f64, hi: f64) -> Vec<Span> {
    let mut sorted: Vec<Span> = spans.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut at = lo;
    for (a, z) in sorted {
        if a > at && a < hi {
            out.push((at, a.min(hi)));
        }
        at = at.max(z);
        if at >= hi {
            break;
        }
    }
    if at < hi {
        out.push((at, hi));
    }
    out
}

/// What a request in flight was waiting for, in priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Wait {
    Data,
    Script,
    Other,
}

/// The renderer's requests, as spans with what they fetch. One not done by
/// `hi` runs to it.
fn requests(events: &[Event], pid: i64, hi: f64) -> Vec<(Span, Wait)> {
    let mut sent: Vec<(String, f64, Wait)> = Vec::new();
    let mut done: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for e in events.iter().filter(|e| e.pid == pid) {
        match &e.detail {
            Detail::Send { id, kind } => {
                let wait = match kind.as_str() {
                    "Fetch" | "XHR" | "EventSource" | "WebSocket" => Wait::Data,
                    "Script" => Wait::Script,
                    _ => Wait::Other,
                };
                sent.push((id.clone(), e.ts, wait));
            }
            Detail::Finish { id } => {
                done.insert(id.as_str(), e.ts);
            }
            _ => {}
        }
    }
    sent.into_iter()
        .map(|(id, at, wait)| {
            let end = done
                .get(id.as_str())
                .copied()
                .filter(|&d| d >= at)
                .unwrap_or(hi);
            ((at, end), wait)
        })
        .collect()
}

/// Splits an idle span after the document by what was in flight.
fn waiting(span: Span, requests: &[(Span, Wait)], b: &mut Breakdown) {
    let mut cuts = vec![span.0, span.1];
    for &((a, z), _) in requests {
        for t in [a, z] {
            if t > span.0 && t < span.1 {
                cuts.push(t);
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    for pair in cuts.windows(2) {
        let (a, z) = (pair[0], pair[1]);
        let mid = (a + z) / 2.0;
        let most = requests
            .iter()
            .filter(|((ra, rz), _)| *ra <= mid && mid < *rz)
            .map(|(_, w)| *w)
            .min();
        let ms = (z - a) / 1000.0;
        match most {
            Some(Wait::Data) => b.data_ms += ms,
            Some(Wait::Script) => b.scripts_ms += ms,
            Some(Wait::Other) => b.other_net_ms += ms,
            None => b.rest_ms += ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;
    use serde_json::json;

    use super::*;

    fn slice(ts: f64, dur: f64, kind: Option<Work>) -> Event {
        Event {
            ph: b'X',
            ts,
            dur,
            pid: 2,
            tid: 1,
            detail: Detail::Slice(kind),
        }
    }

    fn instant(ts: f64, detail: Detail) -> Event {
        Event {
            ph: b'I',
            ts,
            dur: 0.0,
            pid: 2,
            tid: 1,
            detail,
        }
    }

    #[test]
    fn every_ms_of_the_window_lands_in_one_part() -> anyhow::Result<()> {
        // Times in ms; the trace counts µs.
        let ms = 1000.0;
        let nav = |ts: f64| {
            instant(
                ts,
                Detail::Navigation {
                    url: "https://a.org/".into(),
                    main: true,
                },
            )
        };
        let events = vec![
            nav(0.0),
            // A task of 100 ms from 300: 40 of script, of which 10 compile, then 60 of unknown.
            slice(300.0 * ms, 100.0 * ms, None),
            slice(300.0 * ms, 40.0 * ms, Some(Work::Script)),
            slice(310.0 * ms, 10.0 * ms, Some(Work::Compile)),
            // Style from 450 to 470.
            slice(450.0 * ms, 20.0 * ms, Some(Work::Style)),
            instant(
                420.0 * ms,
                Detail::Send {
                    id: "1".into(),
                    kind: "Fetch".into(),
                },
            ),
            instant(500.0 * ms, Detail::Finish { id: "1".into() }),
            instant(
                480.0 * ms,
                Detail::Send {
                    id: "2".into(),
                    kind: "Script".into(),
                },
            ),
            instant(550.0 * ms, Detail::Finish { id: "2".into() }),
        ];
        let doc = Nav {
            fetch_start: 5.0,
            dns_start: 10.0,
            connect_end: 30.0,
            request_start: 30.0,
            response_start: 230.0,
            response_end: 320.0,
            ..Nav::default()
        };
        let b = of(&events, &doc, 600.0).context("no breakdown")?;
        assert_eq!(b.window_ms, 600.0);
        assert_eq!(b.redirect_ms, 10.0);
        assert_eq!(b.connect_ms, 20.0);
        assert_eq!(b.server_ms, 200.0);
        // The body from 230 to 320, less the task from 300.
        assert_eq!(b.body_ms, 70.0);
        assert_eq!(b.boot_js_ms, 30.0);
        assert_eq!(b.compile_ms, 10.0);
        assert_eq!(b.style_ms, 20.0);
        // Idle 400 to 450 and 470 to 600: fetch 420 to 500, script to 550.
        assert_eq!(b.data_ms, 30.0 + 10.0 + 20.0);
        assert_eq!(b.scripts_ms, 50.0);
        // The task's unknown 60 ms, and idle 400 to 420 and 550 to 600.
        assert_eq!(b.rest_ms, 60.0 + 20.0 + 50.0);
        let sum: f64 = b.parts().iter().map(|p| p.1).sum();
        assert!((sum - b.window_ms).abs() < 1e-6);
        assert_eq!(b.page_redirects, 0);
        Ok(())
    }

    #[test]
    fn a_redirect_in_the_page_counts_from_the_first_navigation() -> anyhow::Result<()> {
        let nav = |ts: f64, pid: i64| Event {
            pid,
            ..instant(
                ts,
                Detail::Navigation {
                    url: "https://a.org/".into(),
                    main: true,
                },
            )
        };
        let events = vec![nav(0.0, 9), nav(200_000.0, 2)];
        let b = of(&events, &Nav::default(), 100.0).context("no breakdown")?;
        assert_eq!(b.window_ms, 300.0);
        assert_eq!(b.redirect_ms, 200.0);
        assert_eq!((b.page_redirects, b.renderer), (1, 2));
        Ok(())
    }

    #[test]
    fn trace_events_read_their_kind() {
        let e = Event::from_trace(&json!({ "ph": "X", "name": "V8.CompileCode", "ts": 5.0,
            "dur": 2.0, "pid": 1, "tid": 3 }));
        assert_eq!(
            e.map(|e| e.detail),
            Some(Detail::Slice(Some(Work::Compile)))
        );
        let e = Event::from_trace(&json!({ "ph": "R", "name": "navigationStart", "ts": 1.0,
            "pid": 1, "tid": 3, "args": { "data": { "documentLoaderURL": "https://a.org/",
            "isLoadingMainFrame": true } } }));
        assert!(matches!(
            e.map(|e| e.detail),
            Some(Detail::Navigation { main: true, .. })
        ));
        assert!(Event::from_trace(&json!({ "ph": "M", "name": "thread_name" })).is_none());
        let send = |fetch_type: &str| {
            Event::from_trace(
                &json!({ "ph": "I", "name": "ResourceSendRequest", "ts": 1.0,
                "args": { "data": { "requestId": "1", "resourceType": "Other",
                "initiator": { "fetchType": fetch_type } } } }),
            )
            .map(|e| e.detail)
        };
        assert_eq!(
            send("fetch"),
            Some(Detail::Send {
                id: "1".into(),
                kind: "Fetch".into()
            })
        );
        assert_eq!(
            send(""),
            Some(Detail::Send {
                id: "1".into(),
                kind: "Other".into()
            })
        );
    }
}
