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

const PRELUDE: &str = include_str!("prelude.js");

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

fn fetch_script(
    host: &tokio::sync::mpsc::UnboundedSender<HostRequest>,
    url: &Url,
) -> Result<String, LiteError> {
    let (reply, answer) = mpsc::channel();
    host.send(HostRequest::FetchScript {
        url: url.clone(),
        reply,
    })
    .map_err(|_| LiteError::Script("page closed while fetching a script".into()))?;
    answer
        .recv_timeout(SCRIPT_TIME_LIMIT)
        .map_err(|_| LiteError::unsupported("script fetch timed out"))?
}

/// What to do with a `script` element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
    /// A classic script. Run it.
    Classic,
    /// A module script. Not supported yet, so the page escalates.
    Module,
    /// A data block or a `nomodule` fallback. Never run.
    Skip,
}

/// Classifies a script by its `type` attribute and whether it has `nomodule`.
///
/// Like a browser that supports modules, `nomodule` scripts are skipped.
#[must_use]
pub fn classify_script(kind: Option<&str>, nomodule: bool) -> ScriptKind {
    let kind = kind.map(|k| k.trim().to_ascii_lowercase());
    match kind.as_deref() {
        Some("module") => ScriptKind::Module,
        _ if nomodule => ScriptKind::Skip,
        None
        | Some(
            ""
            | "text/javascript"
            | "application/javascript"
            | "text/ecmascript"
            | "application/ecmascript"
            | "application/x-javascript"
            | "text/jscript",
        ) => ScriptKind::Classic,
        Some(_) => ScriptKind::Skip,
    }
}

/// Turns a script result into the load's result.
fn check(state: &Shared, name: &str, result: Result<(), Fail>) -> Result<(), LiteError> {
    if let Some(what) = state.borrow().unsupported.clone() {
        return Err(LiteError::Unsupported(what));
    }
    match result {
        Ok(()) => Ok(()),
        Err(Fail::Terminated) => Err(LiteError::unsupported("script time limit")),
        Err(Fail::Threw {
            message,
            missing: true,
        }) => Err(LiteError::unsupported(format!(
            "script error in {name}: {message}"
        ))),
        Err(Fail::Threw { message, .. }) => {
            tracing::debug!(script = name, %message, "uncaught script error");
            Ok(())
        }
    }
}

fn execute(scope: &mut v8::PinScope<'_, '_>, name: &str, source: &str) -> Result<(), Fail> {
    evaluate(scope, name, source).map(drop)
}

/// Compiles and runs `source`, returning whether the result is truthy.
fn evaluate(scope: &mut v8::PinScope<'_, '_>, name: &str, source: &str) -> Result<bool, Fail> {
    v8::tc_scope!(let tc, scope);
    let threw = |message: &str| Fail::Threw {
        message: message.to_owned(),
        missing: false,
    };
    let code = v8::String::new(tc, source).ok_or_else(|| threw("source too large"))?;
    let resource = v8::String::new(tc, name).ok_or_else(|| threw("bad script name"))?;
    let origin = v8::ScriptOrigin::new(
        tc,
        resource.into(),
        0,
        0,
        false,
        0,
        None,
        false,
        false,
        false,
        None,
    );
    let Some(script) = v8::Script::compile(tc, code, Some(&origin)) else {
        return Err(caught(tc));
    };
    match script.run(tc) {
        Some(value) => Ok(value.boolean_value(tc)),
        None => Err(caught(tc)),
    }
}

fn caught(tc: &mut v8::PinnedRef<'_, v8::TryCatch<'_, '_, v8::HandleScope<'_>>>) -> Fail {
    if tc.has_terminated() {
        return Fail::Terminated;
    }
    let message = tc
        .exception()
        .map(|e| e.to_rust_string_lossy(tc))
        .unwrap_or_else(|| "unknown error".into());
    let missing = message.starts_with("TypeError") || message.starts_with("ReferenceError");
    Fail::Threw { message, missing }
}

// Native functions. Each one is a plain fn so V8 can take it as a callback.

macro_rules! natives {
    ($scope:expr, $obj:expr, $($name:ident),* $(,)?) => {{
        $(
            let key = v8::String::new($scope, stringify!($name))?;
            let f = v8::Function::new($scope, $name)?;
            $obj.set($scope, key.into(), f.into())?;
        )*
    }};
}

fn install_natives(scope: &mut v8::PinScope<'_, '_>) -> Option<()> {
    let obj = v8::Object::new(scope);
    natives!(
        scope,
        obj,
        node_type,
        tag,
        parent,
        children,
        elements,
        by_id,
        contains,
        create,
        insert,
        remove,
        get_attr,
        set_attr,
        remove_attr,
        attrs,
        text,
        set_text,
        inner_html,
        set_inner_html,
        outer_html,
        clone,
        template_content,
        cookie,
        set_cookie,
        page_url,
        base_url,
        set_page_url,
        parse_url,
        user_agent,
        log,
        unsupported,
    );
    let global = scope.get_current_context().global(scope);
    let key = v8::String::new(scope, "__tandem")?;
    global.set(scope, key.into(), obj.into())?;
    Some(())
}

type Args<'a> = v8::FunctionCallbackArguments<'a>;
type Ret<'a> = v8::ReturnValue<'a, v8::Value>;

fn shared(scope: &v8::PinScope<'_, '_>) -> Option<Shared> {
    scope.get_slot::<Shared>().cloned()
}

fn arg_id(scope: &v8::PinScope<'_, '_>, args: &Args<'_>, i: i32) -> Option<NodeId> {
    let n = args.get(i).integer_value(scope)?;
    usize::try_from(n).ok().map(NodeId)
}

fn arg_str(scope: &v8::PinScope<'_, '_>, args: &Args<'_>, i: i32) -> String {
    args.get(i).to_rust_string_lossy(scope)
}

fn set_str(scope: &v8::PinScope<'_, '_>, rv: &mut Ret<'_>, s: &str) {
    if let Some(s) = v8::String::new(scope, s) {
        rv.set(s.into());
    }
}

fn set_ids(scope: &v8::PinScope<'_, '_>, rv: &mut Ret<'_>, ids: impl Iterator<Item = NodeId>) {
    let values: Vec<v8::Local<'_, v8::Value>> = ids
        .map(|id| v8::Number::new(scope, id.0 as f64).into())
        .collect();
    rv.set(v8::Array::new_with_elements(scope, &values).into());
}

fn throw(scope: &mut v8::PinScope<'_, '_>, name: &str, message: &str) {
    // A DOMException-like error. The prelude turns `name` into the error's name.
    let Some(msg) = v8::String::new(scope, &format!("{name}: {message}")) else {
        return;
    };
    let exc = v8::Exception::error(scope, msg);
    if let (Some(obj), Some(key), Some(value)) = (
        exc.to_object(scope),
        v8::String::new(scope, "name"),
        v8::String::new(scope, name),
    ) {
        let _ = obj.set(scope, key.into(), value.into());
    }
    scope.throw_exception(exc);
}

fn node_type(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let kind = arg_id(scope, &args, 0)
        .and_then(|id| state.borrow().doc.get(id).map(|n| node_kind(&n.data)))
        .unwrap_or(-1);
    rv.set_int32(kind);
}

fn node_kind(data: &NodeData) -> i32 {
    match data {
        NodeData::Element { .. } => 1,
        NodeData::Text(_) => 3,
        NodeData::Comment(_) => 8,
        NodeData::Document => 9,
        NodeData::Fragment => 11,
    }
}

fn tag(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let st = state.borrow();
    match arg_id(scope, &args, 0).and_then(|id| st.doc.get(id)?.tag()) {
        Some(t) => set_str(scope, &mut rv, t),
        None => rv.set_null(),
    }
}

fn parent(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let p = arg_id(scope, &args, 0).and_then(|id| state.borrow().doc.get(id)?.parent);
    rv.set_int32(p.and_then(|p| i32::try_from(p.0).ok()).unwrap_or(-1));
}

fn children(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let ids = arg_id(scope, &args, 0)
        .and_then(|id| state.borrow().doc.get(id).map(|n| n.children.clone()))
        .unwrap_or_default();
    set_ids(scope, &mut rv, ids.into_iter());
}

/// Every element under the node, not including it, in document order.
fn elements(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(root) = arg_id(scope, &args, 0) else {
        return set_ids(scope, &mut rv, std::iter::empty());
    };
    let st = state.borrow();
    let ids: Vec<NodeId> = st
        .doc
        .descendants(root)
        .into_iter()
        .skip(1)
        .filter(|&id| st.doc.get(id).and_then(|n| n.tag()).is_some())
        .collect();
    drop(st);
    set_ids(scope, &mut rv, ids.into_iter());
}

fn by_id(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let root = arg_id(scope, &args, 0).unwrap_or(Document::ROOT);
    let want = arg_str(scope, &args, 1);
    let st = state.borrow();
    let found = st
        .doc
        .descendants(root)
        .into_iter()
        .find(|&id| st.doc.get(id).and_then(|n| n.attr("id")) == Some(want.as_str()));
    rv.set_int32(found.and_then(|id| i32::try_from(id.0).ok()).unwrap_or(-1));
}

fn contains(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let (Some(a), Some(b)) = (arg_id(scope, &args, 0), arg_id(scope, &args, 1)) else {
        return rv.set_bool(false);
    };
    rv.set_bool(state.borrow().doc.is_inclusive_ancestor(a, b));
}

/// `create(kind, value)`: 1 HTML element, 2 element keeping case, 3 text, 8 comment,
/// 11 fragment.
fn create(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let kind = args.get(0).int32_value(scope).unwrap_or(0);
    let value = arg_str(scope, &args, 1);
    let data = match kind {
        1 => NodeData::Element {
            name: value.to_ascii_lowercase(),
            attrs: Vec::new(),
        },
        2 => NodeData::Element {
            name: value,
            attrs: Vec::new(),
        },
        3 => NodeData::Text(value),
        8 => NodeData::Comment(value),
        11 => NodeData::Fragment,
        _ => return throw(scope, "NotSupportedError", "unknown node kind"),
    };
    let id = state.borrow_mut().doc.create(data);
    rv.set_int32(i32::try_from(id.0).unwrap_or(-1));
}

/// `insert(parent, child, before)`. `before` is -1 to append. A fragment child moves
/// its children instead.
fn insert(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let (Some(parent), Some(child)) = (arg_id(scope, &args, 0), arg_id(scope, &args, 1)) else {
        return throw(scope, "NotFoundError", "bad node");
    };
    let before = arg_id(scope, &args, 2);
    let error = {
        let mut st = state.borrow_mut();
        insert_checked(&mut st, parent, child, before).err()
    };
    if let Some((name, message)) = error {
        throw(scope, name, message);
    }
}

fn insert_checked(
    st: &mut State,
    parent: NodeId,
    child: NodeId,
    before: Option<NodeId>,
) -> Result<(), (&'static str, &'static str)> {
    let doc = &mut st.doc;
    let (Some(p), Some(c)) = (doc.get(parent), doc.get(child)) else {
        return Err(("NotFoundError", "node is not in this document"));
    };
    if !matches!(
        p.data,
        NodeData::Element { .. } | NodeData::Document | NodeData::Fragment
    ) || matches!(c.data, NodeData::Document)
        || doc.is_inclusive_ancestor(child, parent)
    {
        return Err(("HierarchyRequestError", "the new child cannot go here"));
    }
    if let Some(b) = before {
        if doc.get(b).and_then(|n| n.parent) != Some(parent) {
            return Err((
                "NotFoundError",
                "reference node is not a child of this node",
            ));
        }
        if b == child {
            return Ok(());
        }
    }
    let moved = if matches!(c.data, NodeData::Fragment) {
        c.children.clone()
    } else {
        vec![child]
    };
    for &node in &moved {
        match before {
            Some(b) => doc.insert_before(b, node),
            None => doc.append_child(parent, node),
        }
    }
    // Scripts that land in the live document run later, like async scripts.
    if doc.is_inclusive_ancestor(Document::ROOT, parent) {
        for node in moved {
            for id in doc.descendants(node) {
                if doc.get(id).and_then(|n| n.tag()) == Some("script") && st.started.insert(id) {
                    st.pending.push_back(id);
                }
            }
        }
    }
    Ok(())
}

fn remove(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    if let Some(id) = arg_id(scope, &args, 0)
        && state.borrow().doc.get(id).is_some()
    {
        state.borrow_mut().doc.detach(id);
    }
}

fn get_attr(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let key = arg_str(scope, &args, 1);
    let st = state.borrow();
    match arg_id(scope, &args, 0).and_then(|id| st.doc.get(id)?.attr(&key)) {
        Some(v) => set_str(scope, &mut rv, v),
        None => rv.set_null(),
    }
}

fn set_attr(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let key = arg_str(scope, &args, 1);
    let value = arg_str(scope, &args, 2);
    let valid = !key.is_empty()
        && !key
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '>' | '/' | '=' | '<'));
    if !valid {
        return throw(scope, "InvalidCharacterError", "bad attribute name");
    }
    if let Some(id) = arg_id(scope, &args, 0) {
        state.borrow_mut().doc.set_attr(id, &key, &value);
    }
}

fn remove_attr(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let key = arg_str(scope, &args, 1);
    if let Some(id) = arg_id(scope, &args, 0) {
        state.borrow_mut().doc.remove_attr(id, &key);
    }
}

/// Attributes as a flat array: name, value, name, value.
fn attrs(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let pairs = match arg_id(scope, &args, 0).and_then(|id| state.borrow().doc.get(id).cloned()) {
        Some(crate::dom::Node {
            data: NodeData::Element { attrs, .. },
            ..
        }) => attrs,
        _ => Vec::new(),
    };
    let mut values: Vec<v8::Local<'_, v8::Value>> = Vec::with_capacity(pairs.len() * 2);
    for (k, v) in &pairs {
        for s in [k, v] {
            if let Some(s) = v8::String::new(scope, s) {
                values.push(s.into());
            }
        }
    }
    rv.set(v8::Array::new_with_elements(scope, &values).into());
}

fn text(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let st = state.borrow();
    let Some(id) = arg_id(scope, &args, 0) else {
        return rv.set_null();
    };
    let out = match st.doc.get(id).map(|n| &n.data) {
        Some(NodeData::Text(t) | NodeData::Comment(t)) => t.clone(),
        Some(_) => st.doc.raw_text(id),
        None => return rv.set_null(),
    };
    drop(st);
    set_str(scope, &mut rv, &out);
}

fn set_text(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let value = arg_str(scope, &args, 1);
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let mut st = state.borrow_mut();
    match st.doc.get(id).map(|n| &n.data) {
        Some(NodeData::Text(_) | NodeData::Comment(_)) => st.doc.set_data(id, &value),
        Some(NodeData::Element { .. } | NodeData::Fragment) => {
            st.doc.clear_children(id);
            if !value.is_empty() {
                st.doc.append_text(id, &value);
            }
        }
        _ => {}
    }
}

fn inner_html(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let st = state.borrow();
    let target = st.doc.template_contents(id).unwrap_or(id);
    let html = st.doc.inner_html(target);
    drop(st);
    set_str(scope, &mut rv, &html);
}

fn outer_html(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let html = state.borrow().doc.outer_html(id);
    set_str(scope, &mut rv, &html);
}

/// Replaces a node's children with parsed HTML. Scripts in it never run, as in a browser.
fn set_inner_html(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let html = arg_str(scope, &args, 1);
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let mut st = state.borrow_mut();
    let Some(node) = st.doc.get(id) else { return };
    let context = node.tag().unwrap_or("div").to_owned();
    let target = if context == "template" {
        st.doc.template_contents_or_create(id)
    } else {
        id
    };
    let parsed = crate::parse::parse_fragment(&html, &context);
    st.doc.clear_children(target);
    let roots = parsed
        .get(Document::ROOT)
        .map(|r| r.children.clone())
        .unwrap_or_default();
    for root in roots {
        if let Some(copy) = st.doc.import(&parsed, root) {
            st.doc.append_child(target, copy);
            let scripts: Vec<NodeId> = st
                .doc
                .descendants(copy)
                .into_iter()
                .filter(|&n| st.doc.get(n).and_then(|n| n.tag()) == Some("script"))
                .collect();
            st.started.extend(scripts);
        }
    }
}

fn clone(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let deep = args.get(1).boolean_value(scope);
    let copy = arg_id(scope, &args, 0).and_then(|id| state.borrow_mut().doc.clone_node(id, deep));
    rv.set_int32(copy.and_then(|c| i32::try_from(c.0).ok()).unwrap_or(-1));
}

fn template_content(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let f = state.borrow_mut().doc.template_contents_or_create(id);
    rv.set_int32(i32::try_from(f.0).unwrap_or(-1));
}

fn cookie(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let st = state.borrow();
    let value = st
        .env
        .sessions
        .script_cookie(st.env.session, &st.env.url)
        .unwrap_or_default();
    drop(st);
    set_str(scope, &mut rv, &value);
}

fn set_cookie(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let value = arg_str(scope, &args, 0);
    let st = state.borrow();
    if let Err(e) = st
        .env
        .sessions
        .set_script_cookie(st.env.session, &st.env.url, &value)
    {
        tracing::debug!(url = %st.env.url, error = %e, "script cookie rejected");
    }
}

fn page_url(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let url = state.borrow().env.url.to_string();
    set_str(scope, &mut rv, &url);
}

fn base_url(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let url = state.borrow().env.base.to_string();
    set_str(scope, &mut rv, &url);
}

/// `history.pushState` and `replaceState`: same-origin URL changes only.
fn set_page_url(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let value = arg_str(scope, &args, 0);
    let next = {
        let st = state.borrow();
        st.env
            .base
            .join(&value)
            .ok()
            .filter(|u| u.origin() == st.env.url.origin())
    };
    match next {
        Some(url) => state.borrow_mut().env.url = url,
        None => throw(scope, "SecurityError", "url is not same origin"),
    }
}

/// `parse_url(input, base)`: an array of URL parts, or null if it does not parse.
fn parse_url(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let input = arg_str(scope, &args, 0);
    let base = args.get(1);
    let parsed = if base.is_null_or_undefined() {
        Url::parse(&input).ok()
    } else {
        let base = base.to_rust_string_lossy(scope);
        Url::parse(&base).ok().and_then(|b| b.join(&input).ok())
    };
    let Some(url) = parsed else {
        return rv.set_null();
    };
    let host = match (url.host_str(), url.port()) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.to_owned(),
        _ => String::new(),
    };
    let parts = [
        url.as_str().to_owned(),
        format!("{}:", url.scheme()),
        url.username().to_owned(),
        url.password().unwrap_or("").to_owned(),
        host,
        url.host_str().unwrap_or("").to_owned(),
        url.port().map(|p| p.to_string()).unwrap_or_default(),
        url.path().to_owned(),
        url.query().map(|q| format!("?{q}")).unwrap_or_default(),
        url.fragment().map(|f| format!("#{f}")).unwrap_or_default(),
        url.origin().ascii_serialization(),
    ];
    let values: Vec<v8::Local<'_, v8::Value>> = parts
        .iter()
        .filter_map(|p| v8::String::new(scope, p).map(Into::into))
        .collect();
    rv.set(v8::Array::new_with_elements(scope, &values).into());
}

fn user_agent(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let ua = state.borrow().env.user_agent.clone();
    set_str(scope, &mut rv, &ua);
}

fn log(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let level = args.get(0).int32_value(scope).unwrap_or(0);
    let message = arg_str(scope, &args, 1);
    match level {
        2.. => tracing::debug!(target: "tandem_engine_lite::console", %message, "console error"),
        _ => tracing::trace!(target: "tandem_engine_lite::console", %message, "console"),
    }
}

/// Records that the page needs a missing feature, then throws so the script stops.
fn unsupported(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let what = arg_str(scope, &args, 0);
    if let Some(state) = shared(scope) {
        let mut st = state.borrow_mut();
        if st.unsupported.is_none() {
            tracing::debug!(url = %st.env.url, %what, "page needs an unsupported feature");
            st.unsupported = Some(what.clone());
        }
    }
    throw(scope, "NotSupportedError", &what);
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
