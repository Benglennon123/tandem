//! JavaScript dialogs and site permission prompts. macOS only.
//!
//! CEF asks through `JsdialogHandler` and `PermissionHandler`. Left alone, an
//! embedded (Alloy style) browser hangs the page on `alert()` with nothing on screen,
//! denies the camera and microphone, and never answers location or notification
//! requests. Here every such request becomes a [`Prompt`] for the app's
//! [`PromptHost`], which draws it over the tab and answers through its [`Reply`].
//!
//! - Permission decisions are remembered per origin in [`SitePermissions`]. A saved
//!   answer is reused without asking, except that a saved allow never applies to a
//!   page an agent drives: the human decides each time.
//! - When the page belongs to an agent, the prompt names the agent, and the agent is
//!   paused through its [`PageOwner`] until the human answers.
//! - With no host installed, dialogs are suppressed and permissions denied, so a page
//!   never hangs.
//!
//! Everything here runs on the CEF UI thread.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
};

use cef::*;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use tandem_core::{Decision, SitePermission};
use tandem_engine::{Attention, AttentionHook, PageOwner};
use tandem_session::{SitePermissions, origin_of};

use crate::notify::NOTIFY_MESSAGE;
use crate::site::{self, Dialog};

/// Identifies one prompt for [`PromptHost::dismiss`].
pub type PromptId = u64;

/// The agent driving a page, if any. Set by the broker through `Page::set_owner`.
pub(crate) type OwnerSlot = Arc<Mutex<Option<PageOwner>>>;

/// What a prompt asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    /// A JavaScript dialog. Blocks the page until answered.
    Dialog(Dialog),
    /// Site permissions. The page keeps running.
    Permission(Vec<SitePermission>),
}

/// A request the human must answer, attached to one tab.
pub struct Prompt {
    /// Unique per prompt.
    pub id: PromptId,
    /// The CEF browser that asked.
    pub browser: i32,
    /// The agent driving the page, to name on the prompt.
    pub agent: Option<String>,
    /// What is asked.
    pub kind: PromptKind,
    /// The text and buttons.
    pub copy: site::Copy,
    /// The browser's view. Draw the prompt over it.
    pub view: Option<Retained<NSView>>,
    /// Answers the page. Dropping it declines.
    pub reply: Reply,
}

impl std::fmt::Debug for Prompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prompt")
            .field("id", &self.id)
            .field("browser", &self.browser)
            .field("agent", &self.agent)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// A web notification a page posted, after its origin was allowed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebNotification {
    /// The page's origin, such as `https://meet.google.com`.
    pub origin: String,
    /// The site's host, for the subtitle.
    pub host: String,
    /// The notification title.
    pub title: String,
    /// The notification body.
    pub body: String,
    /// The page's tag. A later notification with the same tag replaces this one.
    pub tag: String,
}

/// Draws prompts for the human. The app implements it. Called on the UI thread.
pub trait PromptHost {
    /// Shows a prompt over its tab. Answer it with [`Prompt::reply`].
    fn show(&self, prompt: Prompt);
    /// The page took the prompt back, for example by navigating. Remove it.
    fn dismiss(&self, id: PromptId);
    /// Posts a web notification to the system.
    fn notify(&self, notification: WebNotification);
}

struct Installed {
    host: Rc<dyn PromptHost>,
    store: Arc<SitePermissions>,
}

thread_local! {
    static INSTALLED: RefCell<Option<Rc<Installed>>> = const { RefCell::new(None) };
    static PENDING: RefCell<HashMap<PromptId, Entry>> = RefCell::new(HashMap::new());
    static NEXT_ID: std::cell::Cell<PromptId> = const { std::cell::Cell::new(1) };
}

/// Installs the app's prompt host and the saved permissions. Call once on the UI
/// thread before any page loads.
pub fn install(host: Rc<dyn PromptHost>, store: Arc<SitePermissions>) {
    INSTALLED.with(|i| *i.borrow_mut() = Some(Rc::new(Installed { host, store })));
}

fn installed() -> Option<Rc<Installed>> {
    INSTALLED.with(|i| i.borrow().clone())
}

/// Saves the answer to a permission prompt.
struct Save {
    store: Arc<SitePermissions>,
    origin: String,
    permissions: Vec<SitePermission>,
}

impl Save {
    fn apply(self, allow: bool) {
        let decision = if allow {
            Decision::Allow
        } else {
            Decision::Deny
        };
        let decisions = self.permissions.iter().map(|p| (*p, decision));
        if let Err(error) = self.store.set(&self.origin, decisions) {
            tracing::warn!(%error, origin = %self.origin, "could not save site permissions");
        }
    }
}

/// The CEF callback a prompt answers.
enum Callback {
    Dialog(JsdialogCallback),
    Media {
        callback: MediaAccessCallback,
        /// Bits already allowed by saved decisions.
        granted: u32,
        /// Bits the human is asked about.
        asked: u32,
        save: Option<Save>,
    },
    Permission {
        callback: PermissionPromptCallback,
        /// A saved decision already denies part of the request.
        denied: bool,
        save: Option<Save>,
    },
}

impl Callback {
    /// Answers the page. `None` means the human never answered.
    fn finish(self, answer: Option<(bool, &str)>) {
        let accepted = answer.is_some_and(|(ok, _)| ok);
        match self {
            Self::Dialog(callback) => {
                let text = answer.map_or("", |(_, t)| t);
                callback.cont(i32::from(accepted), Some(&CefString::from(text)));
            }
            Self::Media {
                callback,
                granted,
                asked,
                save,
            } => {
                if let (Some(save), Some(_)) = (save, answer) {
                    save.apply(accepted);
                }
                let bits = granted | if accepted { asked } else { 0 };
                if bits == 0 {
                    callback.cancel();
                } else {
                    callback.cont(bits);
                }
            }
            Self::Permission {
                callback,
                denied,
                save,
            } => {
                let result = match answer {
                    None => PermissionRequestResult::DISMISS,
                    Some(_) if accepted && !denied => PermissionRequestResult::ACCEPT,
                    Some(_) => PermissionRequestResult::DENY,
                };
                if let (Some(save), Some(_)) = (save, answer) {
                    save.apply(accepted);
                }
                callback.cont(result);
            }
        }
    }
}

/// A prompt waiting on the human.
struct Entry {
    browser: i32,
    /// CEF's own ID, for permission prompts it may dismiss.
    cef_prompt: Option<u64>,
    is_dialog: bool,
    callback: Option<Callback>,
    attention: Option<AttentionHook>,
}

/// Answers one prompt. Dropping it without answering declines.
pub struct Reply {
    id: PromptId,
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reply").field("id", &self.id).finish()
    }
}

impl Reply {
    /// Accepts or declines. `text` is the field's value for `prompt()`.
    pub fn answer(self, accepted: bool, text: &str) {
        complete(self.id, Some((accepted, text)));
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        complete(self.id, None);
    }
}

/// Removes a pending prompt. Returns its callback, after letting the agent resume.
fn take(id: PromptId) -> Option<Callback> {
    let entry = PENDING.with(|p| p.borrow_mut().remove(&id))?;
    if let Some(attention) = entry.attention {
        attention(Attention::Resolved);
    }
    entry.callback
}

fn complete(id: PromptId, answer: Option<(bool, &str)>) {
    if let Some(callback) = take(id) {
        callback.finish(answer);
    }
}

/// Removes prompts CEF has already given up on, and tells the host.
fn withdraw(ids: Vec<PromptId>) {
    let Some(installed) = installed() else {
        return;
    };
    for id in ids {
        // CEF reset these itself. Drop the callbacks without calling them.
        drop(take(id));
        installed.host.dismiss(id);
    }
}

/// Registers a prompt and hands it to the host.
struct NewPrompt {
    browser: Browser,
    kind: PromptKind,
    copy: site::Copy,
    callback: Callback,
    cef_prompt: Option<u64>,
    owner: Option<PageOwner>,
}

fn present(installed: &Installed, new: NewPrompt) {
    let id = NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    let attention = new.owner.as_ref().map(|o| o.attention.clone());
    if let Some(attention) = &attention {
        attention(Attention::Needed {
            reason: new.copy.reason.clone(),
        });
    }
    let browser = new.browser.identifier();
    PENDING.with(|p| {
        p.borrow_mut().insert(
            id,
            Entry {
                browser,
                cef_prompt: new.cef_prompt,
                is_dialog: matches!(new.kind, PromptKind::Dialog(_)),
                callback: Some(new.callback),
                attention,
            },
        );
    });
    tracing::info!(id, browser, kind = ?new.kind, "prompt shown");
    installed.host.show(Prompt {
        id,
        browser,
        agent: new.owner.map(|o| o.agent),
        kind: new.kind,
        copy: new.copy,
        view: browser_view(&new.browser),
        reply: Reply { id },
    });
}

/// The `NSView` CEF draws the browser in.
fn browser_view(browser: &Browser) -> Option<Retained<NSView>> {
    let handle = browser.host()?.window_handle();
    // SAFETY: on macOS CEF's window handle is the browser's `NSView`, alive while the
    // browser is. Retaining keeps it valid for as long as we hold it.
    unsafe { Retained::retain(handle.cast::<NSView>()) }
}

fn owner_of(slot: &OwnerSlot) -> Option<PageOwner> {
    slot.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Splits a request into permissions already decided and those to ask about.
///
/// A saved allow is ignored for agent pages, so the human decides each time.
fn split(
    store: &SitePermissions,
    origin: Option<&str>,
    permissions: &[SitePermission],
    agent_page: bool,
) -> (
    Vec<SitePermission>,
    Vec<SitePermission>,
    Vec<SitePermission>,
) {
    let saved = origin.map(|o| store.for_origin(o)).unwrap_or_default();
    let (mut allowed, mut denied, mut ask) = (Vec::new(), Vec::new(), Vec::new());
    for p in permissions {
        match saved.get(p) {
            Some(Decision::Deny) => denied.push(*p),
            Some(Decision::Allow) if !agent_page => allowed.push(*p),
            _ => ask.push(*p),
        }
    }
    (allowed, denied, ask)
}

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
            let (Some(installed), Some(browser), Some(callback)) = (installed(), browser, callback)
            else {
                // No host: suppress rather than hang the page on an invisible dialog.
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
            let (Some(installed), Some(browser), Some(callback)) = (installed(), browser, callback)
            else {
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
            let (Some(installed), Some(browser)) = (installed(), browser) else {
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
                    callback.cont(granted);
                }
                return 1;
            }
            present(
                &installed,
                NewPrompt {
                    copy: site::permission_copy(&site::display_host(&url), &ask),
                    kind: PromptKind::Permission(ask.clone()),
                    browser: browser.clone(),
                    callback: Callback::Media {
                        callback: callback.clone(),
                        granted,
                        asked: bits(&ask),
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
            let (permissions, unknown) = site::prompt_permissions(requested_permissions);
            let installed = installed();
            let (Some(installed), Some(browser), 0, false) =
                (installed, browser, unknown, permissions.is_empty())
            else {
                // Nothing tandem asks about, or no host: refuse rather than leave the
                // page waiting forever.
                tracing::info!(requested_permissions, "permission request denied");
                callback.cont(PermissionRequestResult::DENY);
                return 1;
            };
            let url = requesting_origin.map(CefString::to_string).unwrap_or_default();
            let origin = origin_of(&url);
            let owner = owner_of(&self.owner);
            let (_, denied, ask) =
                split(&installed.store, origin.as_deref(), &permissions, owner.is_some());
            if ask.is_empty() {
                let result = if denied.is_empty() {
                    PermissionRequestResult::ACCEPT
                } else {
                    PermissionRequestResult::DENY
                };
                callback.cont(result);
                return 1;
            }
            present(
                &installed,
                NewPrompt {
                    copy: site::permission_copy(&site::display_host(&url), &ask),
                    kind: PromptKind::Permission(ask.clone()),
                    browser: browser.clone(),
                    callback: Callback::Permission {
                        callback: callback.clone(),
                        denied: !denied.is_empty(),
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

/// Handles a notification from a page's renderer. Returns true if it was one.
///
/// The browser decides from the frame's real origin, so a page cannot post for
/// another site. Only origins the human allowed get through.
pub(crate) fn on_process_message(frame: Option<&Frame>, message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != NOTIFY_MESSAGE {
        return false;
    }
    let (Some(installed), Some(frame), Some(args)) = (installed(), frame, message.argument_list())
    else {
        return true;
    };
    let url = CefString::from(&frame.url()).to_string();
    let Some(origin) = origin_of(&url) else {
        return true;
    };
    if installed.store.get(&origin, SitePermission::Notifications) != Some(Decision::Allow) {
        tracing::debug!(%origin, "notification dropped. origin not allowed");
        return true;
    }
    let arg = |i| CefString::from(&args.string(i)).to_string();
    installed.host.notify(WebNotification {
        host: site::display_host(&url),
        origin,
        title: arg(0),
        body: arg(1),
        tag: arg(2),
    });
    true
}
