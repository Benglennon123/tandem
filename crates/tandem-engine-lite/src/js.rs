//! JavaScript runtime on V8, via the `v8` crate (rusty_v8, as used by Deno).
//!
//! Only built with the `v8` feature. Today it can evaluate a script and return the result
//! as a string. Next: DOM bindings over [`crate::dom::Document`], timers, and fetch.

use std::sync::Once;

static INIT: Once = Once::new();

/// Errors from the JS runtime.
#[derive(Debug, thiserror::Error)]
pub enum JsError {
    /// The source could not be turned into a V8 string.
    #[error("source too large or invalid")]
    Source,
    /// Compilation failed.
    #[error("compile error")]
    Compile,
    /// The script threw.
    #[error("script threw")]
    Run,
}

/// Initializes the V8 platform once per process. Safe to call repeatedly.
pub fn init() {
    INIT.call_once(|| {
        let platform = v8::new_default_platform(0, false).make_shared();
        v8::V8::initialize_platform(platform);
        v8::V8::initialize();
    });
}

/// Evaluates `source` in a fresh isolate and context, returning the result as a string.
///
/// # Errors
/// Returns a [`JsError`] if the script fails to compile or throws.
pub fn eval_to_string(source: &str) -> Result<String, JsError> {
    init();
    let isolate = &mut v8::Isolate::new(v8::CreateParams::default());
    v8::scope!(let handle_scope, isolate);
    let context = v8::Context::new(handle_scope, Default::default());
    let scope = &v8::ContextScope::new(handle_scope, context);

    let code = v8::String::new(scope, source).ok_or(JsError::Source)?;
    let script = v8::Script::compile(scope, code, None).ok_or(JsError::Compile)?;
    let result = script.run(scope).ok_or(JsError::Run)?;
    let result = result.to_string(scope).ok_or(JsError::Run)?;
    Ok(result.to_rust_string_lossy(scope))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_simple_expression() {
        assert_eq!(eval_to_string("1 + 2").unwrap(), "3");
    }

    #[test]
    fn reports_syntax_errors() {
        assert!(matches!(eval_to_string("1 +"), Err(JsError::Compile)));
    }
}
