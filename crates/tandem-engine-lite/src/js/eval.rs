//! Running source in V8 and turning results and exceptions into outcomes.

use super::*;

/// Turns a script result into the load's result.
pub(super) fn check(state: &Shared, name: &str, result: Result<(), Fail>) -> Result<(), LiteError> {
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

pub(super) fn execute(
    scope: &mut v8::PinScope<'_, '_>,
    name: &str,
    source: &str,
) -> Result<(), Fail> {
    evaluate(scope, name, source).map(drop)
}

/// Compiles and runs `source`, returning whether the result is truthy.
pub(super) fn evaluate(
    scope: &mut v8::PinScope<'_, '_>,
    name: &str,
    source: &str,
) -> Result<bool, Fail> {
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

pub(super) fn caught(
    tc: &mut v8::PinnedRef<'_, v8::TryCatch<'_, '_, v8::HandleScope<'_>>>,
) -> Fail {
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
