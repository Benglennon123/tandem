//! The CEF handlers: each request becomes a [`super::Prompt`], or is answered at once
//! from saved decisions.

use cef::*;
use tandem_core::SitePermission;

use super::{
    Callback, First, NewPrompt, OwnerSlot, PENDING, PromptKind, Save, ask_system, first_for,
    grant_after_system, host_for, owner_of, present, split, withdraw,
};
use crate::site::{self, Dialog};
use tandem_session::origin_of;

/// The JavaScript dialog handler for one page.
pub(crate) fn dialog_handler(owner: OwnerSlot) -> JsdialogHandler {
    TandemDialogHandler::new(owner)
}

/// The permission handler for one page.
pub(crate) fn permission_handler(owner: OwnerSlot) -> PermissionHandler {
    TandemPermissionHandler::new(owner)
}

wrap_jsdialog_handler! {
    struct TandemDialogHandler {
        owner: OwnerSlot,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            suppress_message: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let host = browser.as_deref().and_then(host_for);
            let (Some(installed), Some(browser), Some(callback)) = (host, browser, callback) else {
                // Suppress rather than hang the page on an invisible dialog.
                if let Some(suppress) = suppress_message {
                    *suppress = 1;
                }
                return 0;
            };
            let message = message_text.map(CefString::to_string).unwrap_or_default();
            let dialog = match dialog_type {
                JsdialogType::CONFIRM => Dialog::Confirm { message },
                JsdialogType::PROMPT => Dialog::Prompt {
                    message,
                    default_text: default_prompt_text.map(CefString::to_string).unwrap_or_default(),
                },
                _ => Dialog::Alert { message },
            };
            let host = site::display_host(&origin_url.map(CefString::to_string).unwrap_or_default());
            present(
                &installed,
                NewPrompt {
                    copy: dialog.copy(&host),
                    kind: PromptKind::Dialog(dialog),
                    note: None,
                    browser: browser.clone(),
                    callback: Callback::Dialog(callback.clone()),
                    cef_prompt: None,
                    owner: owner_of(&self.owner),
                },
            );
            1
        }

        fn on_before_unload_dialog(
            &self,
            browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            is_reload: ::std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> ::std::os::raw::c_int {
            if let (Some(b), Some(reply)) = (browser.as_deref(), callback.as_deref())
                && crate::sign_in_guard::browser::is_loading(b.identifier())
            {
                reply.cont(1, None);
                return 1;
            }
            let host = browser.as_deref().and_then(host_for);
            let (Some(installed), Some(browser)) = (host, browser) else {
                // Let the page go. Returning 0 would have CEF ask in a dialog of its own.
                if let Some(reply) = callback {
                    reply.cont(1, None);
                }
                return 1;
            };
            let Some(callback) = callback else {
                return 0;
            };
            let url = browser
                .main_frame()
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_default();
            let dialog = Dialog::BeforeUnload {
                is_reload: is_reload != 0,
            };
            present(
                &installed,
                NewPrompt {
                    copy: dialog.copy(&site::display_host(&url)),
                    kind: PromptKind::Dialog(dialog),
                    note: None,
                    browser: browser.clone(),
                    callback: Callback::Dialog(callback.clone()),
                    cef_prompt: None,
                    owner: owner_of(&self.owner),
                },
            );
            1
        }

        fn on_reset_dialog_state(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else {
                return;
            };
            let id = browser.identifier();
            let ids = PENDING.with(|p| {
                p.borrow()
                    .iter()
                    .filter(|(_, e)| e.browser == id && e.is_dialog)
                    .map(|(k, _)| *k)
                    .collect()
            });
            withdraw(ids);
        }
    }
}

wrap_permission_handler! {
    struct TandemPermissionHandler {
        owner: OwnerSlot,
    }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else {
                return 0;
            };
            if browser.as_deref().is_some_and(|b| {
                crate::ahead::refuse(b.identifier(), crate::ahead::Holdback::Permission)
            }) {
                callback.cancel();
                return 1;
            }
            let host = browser.as_deref().and_then(host_for);
            let (Some(installed), Some(browser)) = (host, browser) else {
                callback.cancel();
                return 1;
            };
            let url = requesting_origin.map(CefString::to_string).unwrap_or_default();
            let origin = origin_of(&url);
            let asked_for = site::media_permissions(requested_permissions);
            let permissions: Vec<_> = asked_for.iter().map(|(p, _)| *p).collect();
            let owner = owner_of(&self.owner);
            let (allowed, _, ask) =
                split(&installed.store, origin.as_deref(), &permissions, owner.is_some());
            let bits = |set: &[SitePermission]| {
                asked_for
                    .iter()
                    .filter(|(p, _)| set.contains(p))
                    .fold(0, |acc, (_, b)| acc | b)
            };
            let granted = bits(&allowed);
            if ask.is_empty() {
                if granted == 0 {
                    callback.cancel();
                } else {
                    let callback = callback.clone();
                    grant_after_system(browser.identifier(), &allowed, move || callback.cont(granted));
                }
                return 1;
            }
            // A page with part of it allowed already keeps to the card, which grants both.
            let first = if granted == 0 {
                first_for(&installed, browser, origin.as_deref(), &ask)
            } else {
                First::Card
            };
            match first {
                First::Card => {}
                First::Refuse => {
                    callback.cancel();
                    return 1;
                }
                First::System => {
                    let callback = callback.clone();
                    ask_system(&installed, origin, &ask, move |allowed| {
                        let bits = asked_for
                            .iter()
                            .filter(|(p, _)| allowed.contains(p))
                            .fold(0, |acc, (_, b)| acc | b);
                        if bits == 0 {
                            callback.cancel();
                        } else {
                            callback.cont(bits);
                        }
                    });
                    return 1;
                }
            }
            present(
                &installed,
                NewPrompt {
                    copy: site::permission_copy(&site::display_host(&url), &ask),
                    note: Some(site::permission_note(&site::display_host(&url), &ask)),
                    kind: PromptKind::Permission(ask.clone()),
                    browser: browser.clone(),
                    callback: Callback::Media {
                        callback: callback.clone(),
                        granted,
                        asked: bits(&ask),
                        permissions: permissions.clone(),
                        save: origin.map(|origin| Save {
                            store: installed.store.clone(),
                            origin,
                            permissions: ask,
                        }),
                    },
                    cef_prompt: None,
                    owner,
                },
            );
            1
        }

        fn on_show_permission_prompt(
            &self,
            browser: Option<&mut Browser>,
            prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else {
                return 0;
            };
            if browser.as_deref().is_some_and(|b| {
                crate::ahead::refuse(b.identifier(), crate::ahead::Holdback::Permission)
            }) {
                callback.cont(PermissionRequestResult::DENY);
                return 1;
            }
            let (permissions, unknown) = site::prompt_permissions(requested_permissions);
            let host = browser.as_deref().and_then(host_for);
            let (Some(installed), Some(browser)) = (host, browser) else {
                // Nobody said no, so this is no answer to remember for the site.
                callback.cont(PermissionRequestResult::DISMISS);
                return 1;
            };
            if unknown != 0 || permissions.is_empty() {
                // Nothing tandem asks about: refuse rather than leave the page waiting
                // forever.
                tracing::info!(requested_permissions, "permission request denied");
                callback.cont(PermissionRequestResult::DENY);
                return 1;
            }
            let url = requesting_origin.map(CefString::to_string).unwrap_or_default();
            let origin = origin_of(&url);
            let owner = owner_of(&self.owner);
            let (_, denied, ask) =
                split(&installed.store, origin.as_deref(), &permissions, owner.is_some());
            if ask.is_empty() {
                if denied.is_empty() {
                    let callback = callback.clone();
                    grant_after_system(browser.identifier(), &permissions, move || {
                        callback.cont(PermissionRequestResult::ACCEPT);
                    });
                } else {
                    callback.cont(PermissionRequestResult::DENY);
                }
                return 1;
            }
            // Every part must be up to the system. Anything else keeps to the card.
            let first = if ask.len() == permissions.len() {
                first_for(&installed, browser, origin.as_deref(), &ask)
            } else {
                First::Card
            };
            match first {
                First::Card => {}
                First::Refuse => {
                    callback.cont(PermissionRequestResult::DISMISS);
                    return 1;
                }
                First::System => {
                    let callback = callback.clone();
                    ask_system(&installed, origin, &ask, move |allowed| {
                        // No is no answer to remember for the site, so it may ask again.
                        callback.cont(if allowed.len() == permissions.len() {
                            PermissionRequestResult::ACCEPT
                        } else {
                            PermissionRequestResult::DISMISS
                        });
                    });
                    return 1;
                }
            }
            present(
                &installed,
                NewPrompt {
                    copy: site::permission_copy(&site::display_host(&url), &ask),
                    note: Some(site::permission_note(&site::display_host(&url), &ask)),
                    kind: PromptKind::Permission(ask.clone()),
                    browser: browser.clone(),
                    callback: Callback::Permission {
                        callback: callback.clone(),
                        denied: !denied.is_empty(),
                        permissions: permissions.clone(),
                        save: origin.map(|origin| Save {
                            store: installed.store.clone(),
                            origin,
                            permissions: ask,
                        }),
                    },
                    cef_prompt: Some(prompt_id),
                    owner,
                },
            );
            1
        }

        fn on_dismiss_permission_prompt(
            &self,
            browser: Option<&mut Browser>,
            prompt_id: u64,
            _result: PermissionRequestResult,
        ) {
            let Some(browser) = browser else {
                return;
            };
            let id = browser.identifier();
            let ids = PENDING.with(|p| {
                p.borrow()
                    .iter()
                    .filter(|(_, e)| e.browser == id && e.cef_prompt == Some(prompt_id))
                    .map(|(k, _)| *k)
                    .collect()
            });
            withdraw(ids);
        }
    }
}
