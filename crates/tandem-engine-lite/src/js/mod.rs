//! JavaScript runtime on V8, via the `v8` crate (rusty_v8, as used by Deno).
//!
//! Only built with the `v8` feature. [`spawn_page`] runs a page's scripts against its
//! [`Document`] on a thread of its own, since V8 isolates cannot move between threads.
//!
//! The DOM is exposed through a small set of native functions that take node IDs, and a
//! JS prelude (`prelude.js`) that builds `window`, `document`, `Node`, `Element`, events,
//! timers, `URL` and friends on top of them. Node wrappers are cached by ID, so identity
//! holds.
//!
//! After the parser's scripts run, the thread fires `DOMContentLoaded` and `load`, runs
//! scripts that page code inserts, and runs timers on a virtual clock until the queue is
//! empty or the clock passes [`VIRTUAL_TIME_LIMIT_MS`]. Then it hands the document back.
//!
//! Anything that needs layout, real network from script, navigation or a dialog calls
//! the native `unsupported`. So does an uncaught `TypeError` or `ReferenceError`, which on
//! a working page usually means an API the runtime lacks. Either way the load returns
//! [`LiteError::Unsupported`] and the broker can escalate to CEF.

mod dom_natives;
mod eval;
mod natives;
mod page_natives;
mod scripts;

use self::dom_natives::*;
use self::eval::*;
use self::natives::*;
use self::page_natives::*;
use self::scripts::*;
pub use self::scripts::{ScriptKind, classify_script};

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, mpsc};
use std::time::Duration;

use tandem_core::SessionId;
use tandem_session::SessionStore;
use url::Url;

use crate::dom::{Document, NodeData, NodeId};
use crate::error::LiteError;

static INIT: Once = Once::new();

/// Wall-clock budget for all script work in one page load, fetches included.
pub const SCRIPT_TIME_LIMIT: Duration = Duration::from_secs(20);

/// Timers due after this many virtual milliseconds are dropped. It stops polling loops.
pub const VIRTUAL_TIME_LIMIT_MS: f64 = 10_000.0;

/// Most timer callbacks and inserted scripts run for one page load.
pub const TASK_LIMIT: usize = 10_000;

const PRELUDE: &str = include_str!("../prelude.js");

/// Initializes the V8 platform once per process. Safe to call repeatedly.
pub fn init() {
    INIT.call_once(|| {
        let platform = v8::new_default_platform(0, false).make_shared();
        v8::V8::initialize_platform(platform);
        v8::V8::initialize();
    });
}

/// A parser-inserted classic script, with its source already fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptJob {
    /// The `script` element.
    pub node: NodeId,
    /// Name for error messages: the script URL, or `inline` and the page URL.
    pub name: String,
    /// Source text.
    pub source: String,
}

/// What a page's scripts can see of the outside world.
#[derive(Debug, Clone)]
pub struct PageEnv {
    /// The page URL, after redirects. `location` reads it.
    pub url: Url,
    /// The document base URL, from `<base href>` or the page URL.
    pub base: Url,
    /// The session whose cookies `document.cookie` reads and writes.
    pub session: SessionId,
    /// The shared cookie store.
    pub sessions: Arc<SessionStore>,
    /// The `navigator.userAgent` string.
    pub user_agent: String,
}

/// The result of running a page's scripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageOutcome {
    /// The document after scripts changed it.
    pub document: Document,
    /// The page URL, which `history.pushState` may have changed.
    pub url: Url,
}

/// Messages from the script thread to the async side that owns the network.
#[derive(Debug)]
pub enum HostRequest {
    /// Fetch a script that page code inserted, and reply with its source.
    FetchScript {
        /// Absolute script URL.
        url: Url,
        /// Where to send the source or the error.
        reply: mpsc::Sender<Result<String, LiteError>>,
    },
    /// The thread finished. No more messages follow.
    Done(Result<PageOutcome, LiteError>),
}

/// Runs `scripts` against `document` on a new thread.
///
/// The thread sends [`HostRequest::FetchScript`] when page code inserts an external
/// script, and ends with one [`HostRequest::Done`].
///
/// # Errors
/// [`LiteError::Script`] if the thread cannot start.
pub fn spawn_page(
    document: Document,
    env: PageEnv,
    scripts: Vec<ScriptJob>,
    host: tokio::sync::mpsc::UnboundedSender<HostRequest>,
) -> Result<(), LiteError> {
    std::thread::Builder::new()
        .name("tandem-lite-js".into())
        .spawn(move || {
            let result = run_page(document, env, &scripts, &host);
            let _ = host.send(HostRequest::Done(result));
        })
        .map(drop)
        .map_err(|e| LiteError::Script(format!("script thread failed to start: {e}")))
}

/// Runs a page's scripts on the current thread. [`spawn_page`] calls this.
///
/// # Errors
/// [`LiteError::Unsupported`] when the page needs a missing feature or runs too long.
pub fn run_page(
    document: Document,
    env: PageEnv,
    scripts: &[ScriptJob],
    host: &tokio::sync::mpsc::UnboundedSender<HostRequest>,
) -> Result<PageOutcome, LiteError> {
    init();
    let mut started: HashSet<NodeId> = scripts.iter().map(|s| s.node).collect();
    // Scripts the page had but we did not run (other types, failed fetches) never run.
    started.extend(document.scripts().into_iter().map(|s| s.node));
    let state = Rc::new(RefCell::new(State {
        doc: document,
        env,
        unsupported: None,
        started,
        pending: VecDeque::new(),
    }));

    let mut isolate = v8::Isolate::new(v8::CreateParams::default());
    isolate.set_slot(Rc::clone(&state));
    let timed_out = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let watchdog = {
        let handle = isolate.thread_safe_handle();
        let timed_out = Arc::clone(&timed_out);
        std::thread::Builder::new()
            .name("tandem-lite-js-watchdog".into())
            .spawn(move || {
                if done_rx.recv_timeout(SCRIPT_TIME_LIMIT) == Err(mpsc::RecvTimeoutError::Timeout) {
                    timed_out.store(true, Ordering::SeqCst);
                    handle.terminate_execution();
                }
            })
            .map_err(|e| LiteError::Script(format!("watchdog failed to start: {e}")))?
    };

    let result = run_in_isolate(&mut isolate, &state, scripts, host);
    drop(done_tx);
    let _ = watchdog.join();
    drop(isolate);

    if timed_out.load(Ordering::SeqCst) {
        return Err(LiteError::unsupported("script time limit"));
    }
    result?;
    let state = Rc::try_unwrap(state)
        .map(RefCell::into_inner)
        .map_err(|_| LiteError::Script("script state still shared".into()))?;
    Ok(PageOutcome {
        document: state.doc,
        url: state.env.url,
    })
}

/// Per-page state the native functions share. Lives in an isolate slot.
struct State {
    doc: Document,
    env: PageEnv,
    /// The first missing feature the page hit.
    unsupported: Option<String>,
    /// Script elements that already ran or must never run.
    started: HashSet<NodeId>,
    /// Scripts page code inserted, waiting to run.
    pending: VecDeque<NodeId>,
}

type Shared = Rc<RefCell<State>>;

/// How a script run failed.
enum Fail {
    /// The watchdog stopped it.
    Terminated,
    /// It threw. `missing` is true for a `TypeError` or `ReferenceError`.
    Threw { message: String, missing: bool },
}

fn run_in_isolate(
    isolate: &mut v8::OwnedIsolate,
    state: &Shared,
    scripts: &[ScriptJob],
    host: &tokio::sync::mpsc::UnboundedSender<HostRequest>,
) -> Result<(), LiteError> {
    v8::scope!(let scope, isolate);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);

    install_natives(scope).ok_or_else(|| LiteError::Script("natives failed".into()))?;
    match execute(scope, "tandem:prelude", PRELUDE) {
        Ok(()) => {}
        Err(Fail::Terminated) => return Err(LiteError::unsupported("script time limit")),
        Err(Fail::Threw { message, .. }) => {
            return Err(LiteError::Script(format!("prelude failed: {message}")));
        }
    }

    for script in scripts {
        run_script(scope, state, script.node, &script.name, &script.source)?;
    }
    call_hook(scope, state, "interactive")?;
    run_pending(scope, state, host)?;
    call_hook(scope, state, "complete")?;

    let mut tasks = 0;
    loop {
        run_pending(scope, state, host)?;
        if tasks >= TASK_LIMIT {
            tracing::debug!(tasks, "task limit reached, stopping timers");
            break;
        }
        tasks += 1;
        if !call_hook(scope, state, "step")? && state.borrow().pending.is_empty() {
            break;
        }
    }
    Ok(())
}

/// Runs one script with `document.currentScript` set to `node`.
fn run_script(
    scope: &mut v8::PinScope<'_, '_>,
    state: &Shared,
    node: NodeId,
    name: &str,
    source: &str,
) -> Result<(), LiteError> {
    let set = format!("__tandemHooks.current({})", node.0);
    let _ = execute(scope, "tandem:hook", &set);
    let result = execute(scope, name, source);
    let _ = execute(scope, "tandem:hook", "__tandemHooks.current(-1)");
    scope.perform_microtask_checkpoint();
    check(state, name, result)
}

/// Calls `__tandemHooks.<hook>()` and returns its result as a bool.
fn call_hook(
    scope: &mut v8::PinScope<'_, '_>,
    state: &Shared,
    hook: &str,
) -> Result<bool, LiteError> {
    let code = format!("__tandemHooks.{hook}()");
    let result = evaluate(scope, "tandem:hook", &code);
    scope.perform_microtask_checkpoint();
    let value = match result {
        Ok(value) => value,
        Err(fail) => {
            check(state, hook, Err(fail))?;
            false
        }
    };
    check(state, hook, Ok(()))?;
    Ok(value)
}

/// Runs scripts that page code inserted, in insertion order.
fn run_pending(
    scope: &mut v8::PinScope<'_, '_>,
    state: &Shared,
    host: &tokio::sync::mpsc::UnboundedSender<HostRequest>,
) -> Result<(), LiteError> {
    loop {
        let Some(node) = state.borrow_mut().pending.pop_front() else {
            return Ok(());
        };
        let job = {
            let st = state.borrow();
            let Some(el) = st.doc.get(node) else { continue };
            match classify_script(el.attr("type"), el.attr("nomodule").is_some()) {
                ScriptKind::Skip => continue,
                ScriptKind::Module => return Err(LiteError::unsupported("module scripts")),
                ScriptKind::Classic => {}
            }
            match el.attr("src") {
                Some(src) => match st.env.base.join(src) {
                    Ok(url) => Err(url),
                    Err(_) => continue,
                },
                None => Ok(st.doc.child_text(node)),
            }
        };
        let (name, source) = match job {
            Ok(inline) => (
                format!("inline script in {}", state.borrow().env.url),
                inline,
            ),
            Err(url) => match fetch_script(host, &url) {
                Ok(source) => (url.to_string(), source),
                Err(LiteError::Unsupported(what)) => return Err(LiteError::Unsupported(what)),
                Err(e) => {
                    tracing::debug!(%url, error = %e, "inserted script failed to load");
                    let hook = format!("__tandemHooks.scriptEvent({}, 'error')", node.0);
                    let _ = evaluate(scope, "tandem:hook", &hook);
                    continue;
                }
            },
        };
        run_script(scope, state, node, &name, &source)?;
        let hook = format!("__tandemHooks.scriptEvent({}, 'load')", node.0);
        let result = evaluate(scope, "tandem:hook", &hook).map(drop);
        scope.perform_microtask_checkpoint();
        check(state, &name, result)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y;
    use crate::parse::parse_document;

    fn env() -> PageEnv {
        let url = Url::parse("https://a.test/start").unwrap();
        PageEnv {
            base: url.clone(),
            url,
            session: SessionId::new(),
            sessions: Arc::new(SessionStore::new()),
            user_agent: "test".into(),
        }
    }

    /// Runs the page's inline scripts with a host that refuses fetches.
    fn run_with(html: &str, env: PageEnv) -> Result<PageOutcome, LiteError> {
        let doc = parse_document(html);
        let scripts = doc
            .scripts()
            .into_iter()
            .filter(|s| s.src.is_none())
            .map(|s| ScriptJob {
                node: s.node,
                name: "inline".into(),
                source: s.source,
            })
            .collect::<Vec<_>>();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        run_page(doc, env, &scripts, &tx)
    }

    fn run(html: &str) -> Result<PageOutcome, LiteError> {
        run_with(html, env())
    }

    fn roles(out: &PageOutcome) -> Vec<(String, Option<String>)> {
        a11y::build(&out.document)
            .root
            .children
            .iter()
            .map(|n| (n.role.clone(), n.name.clone()))
            .collect()
    }

    fn text_of(out: &PageOutcome, id: &str) -> String {
        let doc = &out.document;
        let node = doc
            .descendants(Document::ROOT)
            .into_iter()
            .find(|&n| doc.get(n).unwrap().attr("id") == Some(id))
            .unwrap();
        doc.text_content(node)
    }

    #[test]
    fn script_builds_dom_that_shows_in_the_tree() {
        let out = run(r#"<div id="app"></div><script>
            const app = document.getElementById('app');
            const h = document.createElement('h1');
            h.textContent = 'Hello';
            app.appendChild(h);
            const b = document.createElement('button');
            b.setAttribute('aria-label', 'Save');
            app.append(b);
            app.insertAdjacentHTML('beforeend', '<a href="/x">Go</a><p hidden>gone</p>');
        </script>"#)
        .unwrap();
        assert_eq!(
            roles(&out),
            [
                ("heading".into(), Some("Hello".into())),
                ("button".into(), Some("Save".into())),
                ("link".into(), Some("Go".into())),
            ]
        );
    }

    #[test]
    fn selectors_classes_and_traversal() {
        let out = run(
            r#"<ul id="l"><li class="a b">1</li><li class="b">2</li><li data-k="v">3</li></ul>
            <p id="out"></p><script>
            const r = [];
            r.push(document.querySelectorAll('ul > li.b').length);
            r.push(document.querySelector('li[data-k="v"]').textContent);
            r.push(document.querySelector('#l li:last-child').dataset.k);
            const first = document.querySelector('li');
            first.classList.remove('a'); first.classList.add('c');
            r.push(first.className);
            r.push(first.nextElementSibling.textContent);
            r.push(first.closest('ul').id);
            r.push(first.matches('.c, .z'));
            r.push(document.getElementsByTagName('li').length);
            r.push(document.body.children.length);
            r.push(first.parentNode === document.getElementById('l'));
            document.getElementById('out').textContent = r.join(',');
        </script>"#,
        )
        .unwrap();
        assert_eq!(text_of(&out, "out"), "2,3,v,b c,2,l,true,3,3,true");
    }

    #[test]
    fn events_timers_and_promises_run_in_order() {
        let out = run(r#"<p id="out"></p><script>
            const log = [];
            document.addEventListener('DOMContentLoaded', () => log.push('dcl:' + document.readyState));
            window.addEventListener('load', () => log.push('load'));
            setTimeout(() => log.push('t20'), 20);
            setTimeout(() => log.push('t0'), 0);
            Promise.resolve().then(() => log.push('micro'));
            requestAnimationFrame(() => log.push('raf'));
            const iv = setInterval(() => { log.push('iv'); if (log.filter(x => x === 'iv').length === 2) clearInterval(iv); }, 5);
            setTimeout(() => { document.getElementById('out').textContent = log.join(','); }, 100);
            const btn = document.createElement('button');
            document.body.appendChild(btn);
            document.body.addEventListener('click', e => log.push('bubbled:' + e.target.tagName));
            btn.click();
        </script>"#)
        .unwrap();
        assert_eq!(
            text_of(&out, "out"),
            "bubbled:BUTTON,micro,dcl:interactive,load,t0,iv,iv,raf,t20"
        );
    }

    #[test]
    fn inner_html_and_style_hide() {
        let out = run(r#"<main id="m"></main><script>
            const m = document.getElementById('m');
            m.innerHTML = '<button>One</button><button id="two">Two</button><script>bad()</' + 'script>';
            document.getElementById('two').style.display = 'none';
            if (!m.innerHTML.startsWith('<button>One</button>')) throw new Error('serialize');
        </script>"#)
        .unwrap();
        let tree = a11y::build(&out.document);
        let main = &tree.root.children[0];
        assert_eq!(main.role, "main");
        let names: Vec<_> = main.children.iter().map(|c| c.name.clone()).collect();
        assert_eq!(names, [Some("One".to_owned())]);
    }

    #[test]
    fn cookies_url_and_history() {
        let env = env();
        let sessions = Arc::clone(&env.sessions);
        let session = env.session;
        let url = env.url.clone();
        sessions
            .set_cookie_header(session, &url, "sid=1; HttpOnly")
            .unwrap();
        sessions.set_cookie_header(session, &url, "seen=1").unwrap();
        let out = run_with(
            r#"<p id="out"></p><script>
            document.cookie = 'theme=dark; path=/';
            const u = new URL('/a/b?x=1#h', location.href);
            u.searchParams.set('y', '2 3');
            history.pushState({}, '', '/moved?q=1');
            document.getElementById('out').textContent =
                [document.cookie, u.href, location.pathname + location.search, btoa('hi'), atob('aGk=')].join('|');
        </script>"#,
            env,
        )
        .unwrap();
        assert_eq!(
            text_of(&out, "out"),
            "seen=1; theme=dark|https://a.test/a/b?x=1&y=2+3#h|/moved?q=1|aGk=|hi"
        );
        assert_eq!(out.url.as_str(), "https://a.test/moved?q=1");
        let header = sessions.cookie_header(session, &url).unwrap().unwrap();
        assert!(header.contains("theme=dark") && header.contains("sid=1"));
    }

    #[test]
    fn missing_features_ask_for_escalation() {
        for (html, want) in [
            ("<script>fetch('/api')</script>", "fetch"),
            (
                "<script>document.body.getBoundingClientRect()</script>",
                "layout",
            ),
            (
                "<script>location.href = '/elsewhere'</script>",
                "navigation",
            ),
            ("<script>window.notAThing()</script>", "script error"),
            ("<script>undefinedVariable.x</script>", "script error"),
            ("<script>try { fetch('/a') } catch (e) {}</script>", "fetch"),
            (
                "<script>setTimeout(() => alert('hi'), 5)</script>",
                "dialog",
            ),
        ] {
            match run(html) {
                Err(LiteError::Unsupported(what)) => {
                    assert!(what.contains(want), "{html}: {what}");
                }
                other => panic!("{html}: {other:?}"),
            }
        }
    }

    #[test]
    fn ordinary_errors_do_not_stop_the_page() {
        let out = run(r#"<p id="out"></p><script>throw new Error('boom')</script>
            <script>document.getElementById('out').textContent = 'ran';</script>"#)
        .unwrap();
        assert_eq!(text_of(&out, "out"), "ran");
    }

    #[test]
    fn script_kinds() {
        assert_eq!(classify_script(None, false), ScriptKind::Classic);
        assert_eq!(
            classify_script(Some("Text/JavaScript"), false),
            ScriptKind::Classic
        );
        assert_eq!(classify_script(Some("module"), false), ScriptKind::Module);
        assert_eq!(classify_script(None, true), ScriptKind::Skip);
        assert_eq!(
            classify_script(Some("application/ld+json"), false),
            ScriptKind::Skip
        );
    }

    #[test]
    fn inserted_external_script_is_fetched_through_the_host() {
        let doc = parse_document("<p id='out'></p>");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let host = std::thread::spawn(move || {
            while let Some(msg) = rx.blocking_recv() {
                match msg {
                    HostRequest::FetchScript { url, reply } => {
                        assert_eq!(url.as_str(), "https://a.test/lib.js");
                        let _ = reply.send(Ok(
                            "document.getElementById('out').textContent += 'lib;'".into(),
                        ));
                    }
                    HostRequest::Done(_) => break,
                }
            }
        });
        let scripts = vec![ScriptJob {
            node: Document::ROOT,
            name: "inline".into(),
            source: "const s = document.createElement('script'); s.src = '/lib.js';
                s.onload = () => document.getElementById('out').textContent += 'onload;';
                document.head.appendChild(s);"
                .into(),
        }];
        let out = run_page(doc, env(), &scripts, &tx).unwrap();
        drop(tx);
        host.join().unwrap();
        assert_eq!(text_of(&out, "out"), "lib;onload;");
    }

    #[test]
    fn runaway_script_hits_the_time_limit_without_hanging() {
        // Not run by default: it waits for the full limit.
        if std::env::var_os("TANDEM_SLOW_TESTS").is_none() {
            return;
        }
        let err = run("<script>for(;;){}</script>").unwrap_err();
        assert!(matches!(err, LiteError::Unsupported(w) if w.contains("time limit")));
    }
}
