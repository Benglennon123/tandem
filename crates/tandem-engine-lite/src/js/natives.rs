//! Installs the native functions the prelude builds the DOM on, and their helpers.

use super::*;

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

pub(super) fn install_natives(scope: &mut v8::PinScope<'_, '_>) -> Option<()> {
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

pub(super) type Args<'a> = v8::FunctionCallbackArguments<'a>;
pub(super) type Ret<'a> = v8::ReturnValue<'a, v8::Value>;

pub(super) fn shared(scope: &v8::PinScope<'_, '_>) -> Option<Shared> {
    scope.get_slot::<Shared>().cloned()
}

pub(super) fn arg_id(scope: &v8::PinScope<'_, '_>, args: &Args<'_>, i: i32) -> Option<NodeId> {
    let n = args.get(i).integer_value(scope)?;
    usize::try_from(n).ok().map(NodeId)
}

pub(super) fn arg_str(scope: &v8::PinScope<'_, '_>, args: &Args<'_>, i: i32) -> String {
    args.get(i).to_rust_string_lossy(scope)
}

pub(super) fn set_str(scope: &v8::PinScope<'_, '_>, rv: &mut Ret<'_>, s: &str) {
    if let Some(s) = v8::String::new(scope, s) {
        rv.set(s.into());
    }
}

pub(super) fn set_ids(
    scope: &v8::PinScope<'_, '_>,
    rv: &mut Ret<'_>,
    ids: impl Iterator<Item = NodeId>,
) {
    let values: Vec<v8::Local<'_, v8::Value>> = ids
        .map(|id| v8::Number::new(scope, id.0 as f64).into())
        .collect();
    rv.set(v8::Array::new_with_elements(scope, &values).into());
}

pub(super) fn throw(scope: &mut v8::PinScope<'_, '_>, name: &str, message: &str) {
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
