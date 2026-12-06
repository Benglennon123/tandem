//! Warming a site's connection before a page needs it.
//!
//! CEF has no preconnect call. Two cheap stand-ins do the same work in the
//! profile the page will load in: `resolve_host` fills Chromium's host cache,
//! and a `HEAD` request for the site's root, with the profile's cookies, leaves
//! an open socket with TLS done in the pool a navigation draws from. The request
//! reads no body and follows no redirect. It says it is a prefetch, with
//! `Sec-Purpose: prefetch`, so the server can tell it from a visit. At most one
//! is in flight: a newer one replaces it. See ADR 0054.

use std::cell::RefCell;

use cef::*;

use crate::ahead::WARM_PURPOSE_HEADER;
use crate::profile::ProfileContext;

thread_local! {
    /// The last connecting request, kept so it is not freed mid-way. The next
    /// one replaces it. UI thread only.
    static IN_FLIGHT: RefCell<Option<Urlrequest>> = const { RefCell::new(None) };
}

/// Looks up `origin`'s host and, with `connect`, opens a connection to it, in
/// `profile`'s context or the default one. `origin` is a scheme and host such as
/// `https://example.com/`. Call on the CEF UI thread. Returns at once.
pub fn warm(origin: &str, connect: bool, profile: Option<&ProfileContext>) {
    let context = match profile {
        Some(p) => Some(p.raw()),
        None => request_context_get_global_context(),
    };
    let Some(context) = context else {
        tracing::debug!("no request context to warm");
        return;
    };
    let url = CefString::from(origin);
    let mut resolved = Resolved::new(origin.to_owned());
    context.resolve_host(Some(&url), Some(&mut resolved));
    if !connect {
        return;
    }
    let Some(mut request) = request_create() else {
        return;
    };
    request.set_url(Some(&url));
    request.set_method(Some(&CefString::from("HEAD")));
    // Cookies as a navigation sends them. A request without them would open its
    // socket in a separate pool, which a navigation never reuses.
    request.set_first_party_for_cookies(Some(&url));
    let (name, value) = WARM_PURPOSE_HEADER;
    request.set_header_by_name(
        Some(&CefString::from(name)),
        Some(&CefString::from(value)),
        1,
    );
    let flags = [
        sys::cef_urlrequest_flags_t::UR_FLAG_SKIP_CACHE,
        sys::cef_urlrequest_flags_t::UR_FLAG_ALLOW_STORED_CREDENTIALS,
        sys::cef_urlrequest_flags_t::UR_FLAG_NO_DOWNLOAD_DATA,
        sys::cef_urlrequest_flags_t::UR_FLAG_STOP_ON_REDIRECT,
    ]
    .iter()
    .fold(0, |all, f| all | i32::try_from(f.0).unwrap_or(0));
    request.set_flags(flags);
    let mut client = Connected::new(origin.to_owned());
    let mut context = context;
    let made = urlrequest_create(Some(&mut request), Some(&mut client), Some(&mut context));
    IN_FLIGHT.with(|slot| *slot.borrow_mut() = made);
    tracing::debug!(origin, "connection warming");
}

wrap_resolve_callback! {
    struct Resolved {
        origin: String,
    }

    impl ResolveCallback {
        fn on_resolve_completed(&self, result: Errorcode, _resolved_ips: Option<&mut CefStringList>) {
            let code = sys::cef_errorcode_t::from(result) as i32;
            tracing::debug!(origin = %self.origin, code, "host resolved ahead");
        }
    }
}

wrap_urlrequest_client! {
    struct Connected {
        origin: String,
    }

    impl UrlrequestClient {
        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let status = request
                .as_deref()
                .and_then(ImplUrlrequest::response)
                .map(|r| r.status());
            tracing::debug!(origin = %self.origin, ?status, "connection warmed");
        }
    }
}
