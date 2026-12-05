//! One run on V8: a fresh isolate, the prelude, the host's bindings, then the agent's code.

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use serde_json::{Value, json};
use tandem_v8::v8;

use crate::{CodeModeError, HostCall, HostRequest, Limits, Logs, Outcome};

const PRELUDE: &str = include_str!("prelude.js");
const URL_JS: &str = include_str!("url.js");

use crate::errors::{SCRIPT_NAME, explain};

/// State the natives share. Lives in an isolate slot.
struct State {
    host: tokio::sync::mpsc::UnboundedSender<HostRequest>,
    deadline: Instant,
    logs: Logs,
}

type Shared = Rc<RefCell<State>>;

/// How a script failed.
enum Fail {
    /// A limit stopped it.
    Terminated,
    /// It threw, or did not compile.
    Threw(String),
}

thread_local! {
    /// The isolate on this thread and whether it ran out of heap, for [`near_heap_limit`].
    static HEAP: RefCell<Option<(v8::IsolateHandle, Arc<AtomicBool>)>> = const { RefCell::new(None) };
}

/// Called by V8 when the heap nears its limit. Stops the code instead of letting V8 abort
/// the whole process, and grants room for it to unwind.
// V8 takes this callback as an `unsafe extern "C" fn`. It reads no pointers.
#[allow(unsafe_code)]
unsafe extern "C" fn near_heap_limit(_data: *mut c_void, current: usize, _initial: usize) -> usize {
    HEAP.with(|heap| {
        if let Some((handle, hit)) = heap.borrow().as_ref() {
            hit.store(true, Ordering::SeqCst);
            handle.terminate_execution();
        }
    });
    current.saturating_mul(2)
}

/// Runs `code` on this thread and returns its outcome.
pub(crate) fn run(
    code: &str,
    bindings: &str,
    limits: Limits,
    host: &tokio::sync::mpsc::UnboundedSender<HostRequest>,
) -> Result<Outcome, CodeModeError> {
    tandem_v8::init();
    let state = Rc::new(RefCell::new(State {
        host: host.clone(),
        deadline: Instant::now() + limits.time,
        logs: Logs::new(limits.log_bytes),
    }));

    let params = v8::CreateParams::default().heap_limits(0, limits.heap_bytes);
    let mut isolate = v8::Isolate::new(params);
    isolate.set_slot(Rc::clone(&state));
    let out_of_memory = Arc::new(AtomicBool::new(false));
    HEAP.with(|heap| {
        *heap.borrow_mut() = Some((isolate.thread_safe_handle(), Arc::clone(&out_of_memory)));
    });
    isolate.add_near_heap_limit_callback(near_heap_limit, std::ptr::null_mut());

    let timed_out = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let watchdog = {
        let handle = isolate.thread_safe_handle();
        let timed_out = Arc::clone(&timed_out);
        std::thread::Builder::new()
            .name("tandem-codemode-watchdog".into())
            .spawn(move || {
                if done_rx.recv_timeout(limits.time) == Err(mpsc::RecvTimeoutError::Timeout) {
                    timed_out.store(true, Ordering::SeqCst);
                    handle.terminate_execution();
                }
            })
            .map_err(|e| CodeModeError::Thread(e.to_string()))?
    };

    let result = run_in_isolate(&mut isolate, code, bindings);
    drop(done_tx);
    let _ = watchdog.join();
    HEAP.with(|heap| heap.borrow_mut().take());
    drop(isolate);

    // The code runs in a microtask, where a stop does not surface as an exception, so the
    // flags decide first.
    let result = result?;
    let result = if out_of_memory.load(Ordering::SeqCst) {
        Err(format!(
            "memory limit of {} MB reached",
            limits.heap_bytes / (1024 * 1024)
        ))
    } else if timed_out.load(Ordering::SeqCst) {
        Err(format!(
            "time limit of {} s reached. Do less in one run, or console.log progress as \
             you go: logs come back even when a run fails",
            limits.time.as_secs_f64()
        ))
    } else {
        match result {
            Err(Fail::Terminated) => Err("the run was stopped".to_owned()),
            Err(Fail::Threw(message)) => Err(explain(&message, code)),
            Ok(value) => Ok(value),
        }
    };
    let logs = Rc::try_unwrap(state)
        .map(|state| state.into_inner().logs.finish())
        .map_err(|_| CodeModeError::Setup("run state still shared".into()))?;
    Ok(Outcome { result, logs })
}

/// Sets up the context and runs the code. The outer error is ours, the inner one the code's.
fn run_in_isolate(
    isolate: &mut v8::OwnedIsolate,
    code: &str,
    bindings: &str,
) -> Result<Result<Value, Fail>, CodeModeError> {
    v8::scope!(let scope, isolate);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);

    install_natives(scope).ok_or_else(|| CodeModeError::Setup("natives failed".into()))?;
    for (name, source) in [
        ("tandem:prelude", PRELUDE),
        ("tandem:url", URL_JS),
        ("tandem:bindings", bindings),
    ] {
        match evaluate(scope, name, source) {
            Ok(_) => {}
            Err(Fail::Terminated) => return Ok(Err(Fail::Terminated)),
            Err(Fail::Threw(message)) => {
                return Err(CodeModeError::Setup(format!("{name}: {message}")));
            }
        }
    }

    // The wrapper's first line pushes the agent's code down one line. `evaluate` starts
    // the script at line 0 for it, so every line number is the agent's own.
    let wrapped = format!("__codeMode.start(async () => {{\n{code}\n}});");
    if let Err(fail) = evaluate(scope, SCRIPT_NAME, &wrapped) {
        return Ok(Err(fail));
    }
    scope.perform_microtask_checkpoint();
    let settled = match evaluate(scope, "tandem:settled", "__codeMode.settled()") {
        Ok(Some(json)) => json,
        Ok(None) => {
            return Ok(Err(Fail::Threw(
                "the code is still waiting on a promise that never settles. Code mode has \
                 no timers, fetch or events, so only API calls can be awaited"
                    .into(),
            )));
        }
        Err(fail) => return Ok(Err(fail)),
    };
    let mut reply: serde_json::Map<String, Value> = serde_json::from_str(&settled)
        .map_err(|e| CodeModeError::Setup(format!("bad settled reply: {e}")))?;
    Ok(match (reply.remove("ok"), reply.remove("error")) {
        (Some(value), _) => Ok(value),
        (None, Some(Value::String(message))) => Err(Fail::Threw(message)),
        _ => Err(Fail::Threw(settled)),
    })
}

fn install_natives(scope: &mut v8::PinScope<'_, '_>) -> Option<()> {
    let global = scope.get_current_context().global(scope);
    let natives: [(&str, v8::Local<'_, v8::Function>); 3] = [
        ("__host", v8::Function::new(scope, host)?),
        ("__log", v8::Function::new(scope, log)?),
        ("__url", v8::Function::new(scope, url)?),
    ];
    for (name, f) in natives {
        let key = v8::String::new(scope, name)?;
        global.set(scope, key.into(), f.into())?;
    }
    Some(())
}

/// Compiles and runs `source`. Returns the result if it is a string.
fn evaluate(
    scope: &mut v8::PinScope<'_, '_>,
    name: &str,
    source: &str,
) -> Result<Option<String>, Fail> {
    v8::tc_scope!(let tc, scope);
    let code = v8::String::new(tc, source).ok_or_else(|| Fail::Threw("code too large".into()))?;
    let resource = v8::String::new(tc, name).ok_or_else(|| Fail::Threw("bad name".into()))?;
    // See the wrapper in `run_in_isolate`.
    let line_offset = if name == SCRIPT_NAME { -1 } else { 0 };
    let origin = v8::ScriptOrigin::new(
        tc,
        resource.into(),
        line_offset,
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
        return Err(caught(tc, name));
    };
    match script.run(tc) {
        Some(value) if value.is_string() => Ok(Some(value.to_rust_string_lossy(tc))),
        Some(_) => Ok(None),
        None => Err(caught(tc, name)),
    }
}

fn caught(
    tc: &mut v8::PinnedRef<'_, v8::TryCatch<'_, '_, v8::HandleScope<'_>>>,
    name: &str,
) -> Fail {
    if tc.has_terminated() {
        return Fail::Terminated;
    }
    let message = tc
        .exception()
        .map(|e| e.to_rust_string_lossy(tc))
        .unwrap_or_else(|| "unknown error".into());
    // A syntax error has no stack. Its line goes in as a frame, which `explain` reads.
    let line = tc.message().and_then(|m| m.get_line_number(tc));
    match line {
        Some(line) if name == SCRIPT_NAME => {
            Fail::Threw(format!("{message}\n    at {SCRIPT_NAME}:{line}"))
        }
        _ => Fail::Threw(message),
    }
}

fn shared(scope: &v8::PinScope<'_, '_>) -> Option<Shared> {
    scope.get_slot::<Shared>().cloned()
}

/// `__host(op, argsJson)`: asks the host and returns `{"ok": value}` or `{"error": message}`.
fn host(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments<'_>,
    mut rv: v8::ReturnValue<'_, v8::Value>,
) {
    let Some(state) = shared(scope) else { return };
    let op = args.get(0).to_rust_string_lossy(scope);
    let raw = args.get(1).to_rust_string_lossy(scope);
    let answer = match serde_json::from_str::<Vec<Value>>(&raw) {
        Ok(call_args) => ask(&state, op, call_args),
        Err(e) => Err(format!("arguments are not JSON: {e}")),
    };
    let reply = match answer {
        Ok(value) => json!({ "ok": value }),
        Err(message) => json!({ "error": message }),
    };
    if let Some(s) = v8::String::new(scope, &reply.to_string()) {
        rv.set(s.into());
    }
}

/// Sends one call to the host and waits for its answer, within the run's deadline.
fn ask(state: &Shared, op: String, args: Vec<Value>) -> Result<Value, String> {
    let (host, deadline) = {
        let st = state.borrow();
        (st.host.clone(), st.deadline)
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err("time limit reached".into());
    }
    let (reply, answer) = mpsc::channel();
    tracing::debug!(%op, "code mode call");
    host.send(HostRequest::Call(HostCall { op, args, reply }))
        .map_err(|_| "the host went away".to_owned())?;
    match answer.recv_timeout(remaining) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err("time limit reached".into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("the host went away".into()),
    }
}

/// `__url(op, argsJson)`: one URL op, as `{"ok": value}` or `{"error": message}`.
fn url(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments<'_>,
    mut rv: v8::ReturnValue<'_, v8::Value>,
) {
    let op = args.get(0).to_rust_string_lossy(scope);
    let raw = args.get(1).to_rust_string_lossy(scope);
    let answer = serde_json::from_str::<Vec<Value>>(&raw)
        .map_err(|e| format!("URL: arguments are not JSON: {e}"))
        .and_then(|call_args| crate::url::call(&op, &call_args));
    let reply = match answer {
        Ok(value) => json!({ "ok": value }),
        Err(message) => json!({ "error": message }),
    };
    if let Some(s) = v8::String::new(scope, &reply.to_string()) {
        rv.set(s.into());
    }
}

/// `__log(level, text)`: keeps one console line.
fn log(
    scope: &mut v8::PinScope<'_, '_>,
    args: v8::FunctionCallbackArguments<'_>,
    _rv: v8::ReturnValue<'_, v8::Value>,
) {
    let Some(state) = shared(scope) else { return };
    let level = args.get(0).to_rust_string_lossy(scope);
    let text = args.get(1).to_rust_string_lossy(scope);
    let line = match level.as_str() {
        "log" | "info" => text,
        other => format!("{other}: {text}"),
    };
    state.borrow_mut().logs.push(line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const BINDINGS: &str = "globalThis.api = Object.freeze({ \
        add: (a, b) => __codeMode.call('add', [a, b]), \
        fail: () => __codeMode.call('fail', []), \
    });";

    fn run_with(code: &str, limits: Limits) -> Outcome {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        crate::spawn(code.to_owned(), BINDINGS, limits, tx).unwrap();
        loop {
            match rx.blocking_recv().unwrap() {
                HostRequest::Call(call) => {
                    let answer = match call.op.as_str() {
                        "add" => Ok(json!(
                            call.args[0].as_i64().unwrap() + call.args[1].as_i64().unwrap()
                        )),
                        _ => Err("no such tab".to_owned()),
                    };
                    call.reply.send(answer).unwrap();
                }
                HostRequest::Done(outcome) => return outcome.unwrap(),
            }
        }
    }

    fn run(code: &str) -> Outcome {
        run_with(code, Limits::default())
    }

    #[test]
    fn returns_the_value_as_json() {
        let out = run("return { sum: 1 + 2, list: [1, 'a'] };");
        assert_eq!(out.result, Ok(json!({ "sum": 3, "list": [1, "a"] })));
        assert_eq!(run("const x = 1;").result, Ok(Value::Null));
    }

    #[test]
    fn host_calls_round_trip_and_can_be_awaited() {
        let out = run("const a = await api.add(2, 3); return api.add(a, 10);");
        assert_eq!(out.result, Ok(json!(15)));
    }

    #[test]
    fn host_errors_throw_and_can_be_caught() {
        let out = run("try { api.fail(); } catch (e) { return e.message; }");
        assert_eq!(out.result, Ok(json!("no such tab")));
        let out = run("api.fail();");
        assert!(out.result.unwrap_err().contains("no such tab"));
    }

    #[test]
    fn console_lines_come_back_in_order() {
        let out = run("console.log('a', { b: 1 }); console.warn('careful'); return 1;");
        assert_eq!(out.logs, ["a {\"b\":1}", "warn: careful"]);
        assert_eq!(out.result, Ok(json!(1)));
    }

    #[test]
    fn logs_survive_an_error() {
        let out = run("console.log('before'); throw new Error('boom');");
        assert_eq!(out.logs, ["before"]);
        assert_eq!(
            out.result.unwrap_err(),
            "boom, at line 1: console.log('before'); throw new Error('boom');"
        );
    }

    #[test]
    fn syntax_errors_name_the_agents_line() {
        let out = run("const a = 1;\nconst = 2;");
        let err = out.result.unwrap_err();
        assert!(err.starts_with("SyntaxError"), "{err}");
        assert!(err.ends_with("at line 2: const = 2;"), "{err}");
    }

    #[test]
    fn errors_quote_the_line_the_stack_names() {
        let out = run("const rows = [];
const ref = rows[0].ref;");
        let err = out.result.unwrap_err();
        assert!(err.starts_with("TypeError: "), "{err}");
        assert!(
            err.ends_with("at line 2: const ref = rows[0].ref;"),
            "{err}"
        );
        let out = run("\n\napi.fail();");
        assert_eq!(
            out.result.unwrap_err(),
            "no such tab, at line 3: api.fail();"
        );
    }

    #[test]
    fn a_missing_fetch_points_at_the_page() {
        let err = run("const r = await fetch('/a');").result.unwrap_err();
        let (first, hint) = err.split_once('\n').unwrap();
        assert_eq!(
            first,
            "ReferenceError: fetch is not defined, at line 1: const r = await fetch('/a');"
        );
        assert!(hint.contains("tandem.evaluate"), "{hint}");
    }

    #[test]
    fn the_sandbox_has_no_outside_world() {
        let out = run(
            "return [typeof fetch, typeof setTimeout, typeof require, typeof process, \
             typeof __host, typeof __log, typeof __url];",
        );
        assert_eq!(out.result, Ok(json!(vec!["undefined"; 7])));
    }

    #[test]
    fn urls_work_as_in_a_browser() {
        let out = run(
            "const u = new URL('../wiki/b.html?x=1#top', 'http://127.0.0.1:8740/r/a/read/index.html');
             u.searchParams.append('q', 'a b');
             u.hash = '';
             const p = new URLSearchParams({ n: 'é', m: 2 });
             p.sort();
             return [u.href, u.origin, u.pathname, u.searchParams.get('x'), String(p),
               [...new URLSearchParams('?a=1&a=2').getAll('a')], URL.canParse('nope'),
               JSON.stringify({ u: new URL('https://a.example') })];",
        );
        assert_eq!(
            out.result,
            Ok(json!([
                "http://127.0.0.1:8740/r/a/wiki/b.html?x=1&q=a+b",
                "http://127.0.0.1:8740",
                "/r/a/wiki/b.html",
                "1",
                "m=2&n=%C3%A9",
                ["1", "2"],
                false,
                "{\"u\":\"https://a.example/\"}"
            ]))
        );
        let err = run("new URL('nope');").result.unwrap_err();
        assert!(err.starts_with("TypeError: Invalid URL: nope"), "{err}");
    }

    #[test]
    fn a_promise_that_never_settles_is_an_error() {
        let out = run("await new Promise(() => {});");
        assert!(out.result.unwrap_err().contains("never settles"));
    }

    #[test]
    fn values_that_are_not_json_are_an_error() {
        let out = run("return 10n;");
        assert!(out.result.unwrap_err().contains("not JSON"));
    }

    #[test]
    fn endless_loops_hit_the_time_limit() {
        let limits = Limits {
            time: Duration::from_millis(200),
            ..Limits::default()
        };
        let out = run_with("console.log('start'); while (true) {}", limits);
        assert!(out.result.unwrap_err().contains("time limit"));
        assert_eq!(out.logs, ["start"]);
    }

    #[test]
    fn runaway_memory_stops_the_code_not_the_process() {
        let limits = Limits {
            heap_bytes: 16 * 1024 * 1024,
            ..Limits::default()
        };
        let out = run_with(
            "const a = []; while (true) a.push({ x: [1, 2, 3] });",
            limits,
        );
        assert!(out.result.unwrap_err().contains("memory limit"));
        // A run after it still works.
        assert_eq!(run("return 1;").result, Ok(json!(1)));
    }

    #[test]
    fn runs_are_isolated_from_each_other() {
        assert_eq!(run("globalThis.leak = 1; return 1;").result, Ok(json!(1)));
        assert_eq!(run("return typeof leak;").result, Ok(json!("undefined")));
    }
}
