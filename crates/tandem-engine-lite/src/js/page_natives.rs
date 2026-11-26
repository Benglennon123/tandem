//! Native page functions: cookies, URLs, user agent, logging and escalation.

use super::*;

pub(super) fn cookie(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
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

pub(super) fn set_cookie(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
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

pub(super) fn page_url(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let url = state.borrow().env.url.to_string();
    set_str(scope, &mut rv, &url);
}

pub(super) fn base_url(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let url = state.borrow().env.base.to_string();
    set_str(scope, &mut rv, &url);
}

/// `history.pushState` and `replaceState`: same-origin URL changes only.
pub(super) fn set_page_url(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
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
pub(super) fn parse_url(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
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

pub(super) fn user_agent(scope: &mut v8::PinScope<'_, '_>, _args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let ua = state.borrow().env.user_agent.clone();
    set_str(scope, &mut rv, &ua);
}

pub(super) fn log(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let level = args.get(0).int32_value(scope).unwrap_or(0);
    let message = arg_str(scope, &args, 1);
    match level {
        2.. => tracing::debug!(target: "tandem_engine_lite::console", %message, "console error"),
        _ => tracing::trace!(target: "tandem_engine_lite::console", %message, "console"),
    }
}

/// Records that the page needs a missing feature, then throws so the script stops.
pub(super) fn unsupported(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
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
