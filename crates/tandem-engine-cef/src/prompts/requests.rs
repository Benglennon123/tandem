//! Prompts the request handler raises: HTTP logins and links to other apps.

use cef::*;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

use super::{Callback, NewPrompt, PromptKind, host_for, present};
use crate::{requests, site};

/// Asks the human to sign in for an HTTP login. Returns false if nothing can ask,
/// so CEF cancels the request rather than wait forever.
pub(crate) fn ask_login(
    browser: &Browser,
    host: &str,
    realm: &str,
    is_proxy: bool,
    callback: &AuthCallback,
) -> bool {
    let Some(installed) = host_for(browser) else {
        return false;
    };
    present(
        &installed,
        NewPrompt {
            copy: requests::login_copy(host, realm, is_proxy),
            kind: PromptKind::Login,
            note: None,
            browser: browser.clone(),
            callback: Callback::Login(callback.clone()),
            cef_prompt: None,
            owner: None,
        },
    );
    true
}

/// Opens `url` in its app, at once for a clicked mail or phone link, otherwise once
/// the human says yes. A link no app on this Mac opens is dropped without asking,
/// as Chrome does, so Okta's check for Okta Verify stays quiet when it is not
/// installed instead of ending in macOS's "no application" dialog.
pub(crate) fn ask_open_app(browser: &Browser, url: &str, scheme: &str, user_gesture: bool) {
    if !has_app(url) {
        tracing::info!(scheme, "app link dropped. no app opens it");
        return;
    }
    if requests::opens_without_asking(scheme, user_gesture) {
        open_in_app(url);
        return;
    }
    let Some(installed) = host_for(browser) else {
        tracing::info!(scheme, "app link dropped. nothing can ask");
        return;
    };
    let page = browser
        .main_frame()
        .map(|f| CefString::from(&f.url()).to_string())
        .unwrap_or_default();
    present(
        &installed,
        NewPrompt {
            copy: requests::open_app_copy(&site::display_host(&page), scheme),
            kind: PromptKind::OpenApp(url.to_owned()),
            note: None,
            browser: browser.clone(),
            callback: Callback::OpenApp(url.to_owned()),
            cef_prompt: None,
            owner: None,
        },
    );
}

/// True when macOS has an app for the URL's scheme.
fn has_app(url: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|link| {
        NSWorkspace::sharedWorkspace()
            .URLForApplicationToOpenURL(&link)
            .is_some()
    })
}

/// Hands a URL to the app macOS has for its scheme.
pub(super) fn open_in_app(url: &str) {
    let Some(link) = NSURL::URLWithString(&NSString::from_str(url)) else {
        tracing::warn!("app link is not a valid URL");
        return;
    };
    if !NSWorkspace::sharedWorkspace().openURL(&link) {
        tracing::info!("no app opens this link");
    }
}
