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
//! - When the page belongs to an agent, the prompt names the agent. A prompt the page
//!   waits on, such as a dialog, pauses the agent through its [`PageOwner`] until the
//!   human answers. A permission prompt leaves the tab with the agent, which is told
//!   in a note. Only the human can allow it.
//! - With no host installed, or once the page is closing, dialogs are suppressed and
//!   permissions denied, so a page never hangs. See [`host_for`].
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

mod handlers;
mod requests;
mod sign_in;

pub(crate) use handlers::{dialog_handler, permission_handler};
pub(crate) use requests::{ask_login, ask_open_app};
pub(crate) use sign_in::{ask_sign_in, withdraw_one};

use crate::embed::host_view;
use crate::notify::NOTIFY_MESSAGE;
use crate::site;
pub use crate::site::{Copy, Dialog, Field, Row};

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
    /// An HTTP login. The page waits for it.
    Login,
    /// The page wants another app to open this URL, such as a `zoommtg:` link.
    OpenApp(String),
    /// A site asks the human to sign in with an account they hold elsewhere, through
    /// FedCM. Each row is an answer. See `fedcm`.
    SignIn {
        /// The human pressed the site's sign-in button. Otherwise the site asked on its
        /// own, as the page loaded.
        active: bool,
        /// The identity provider's icon, as image bytes.
        icon: Option<std::sync::Arc<[u8]>>,
        /// The accounts to choose from, in order. Empty for a notice.
        rows: Vec<Row>,
        /// A quiet line under them, such as what the site will get. May be empty.
        note: String,
    },
}

/// What the human chose on a prompt with rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// The accept button.
    Accept,
    /// The decline button.
    Decline,
    /// The row at this index.
    Row(usize),
}

impl PromptKind {
    /// True when the page waits for the answer, so the prompt covers it.
    #[must_use]
    pub fn blocks_page(&self) -> bool {
        matches!(
            self,
            Self::Dialog(_) | Self::Login | Self::SignIn { active: true, .. }
        )
    }

    /// True when the prompt takes keyboard focus. A sign-in the site asked for on its
    /// own leaves focus with the page, so it never catches the human's typing.
    #[must_use]
    pub fn takes_focus(&self) -> bool {
        !matches!(self, Self::SignIn { active: false, .. })
    }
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
    pub copy: Copy,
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

/// Who answers first when a site asks for something the human has not decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum First {
    /// tandem's own prompt over the page.
    Card,
    /// The system's prompt. A yes there counts for this site, so no card shows.
    System,
    /// Nobody. The system keeps it from tandem, and the host has said so.
    Refuse,
}

/// Draws prompts for the human. The app implements it. Called on the UI thread.
pub trait PromptHost {
    /// Shows a prompt over its tab. Answer it with [`Prompt::reply`].
    fn show(&self, prompt: Prompt);
    /// The page took the prompt back, for example by navigating. Remove it.
    fn dismiss(&self, id: PromptId);
    /// Posts a web notification to the system.
    fn notify(&self, notification: WebNotification);
    /// Who answers when the page of `browser` asks for `asked`. `same_origin` is true
    /// when the asking frame has the page's own origin.
    fn first(&self, browser: i32, same_origin: bool, asked: &[SitePermission]) -> First {
        let _ = (browser, same_origin, asked);
        First::Card
    }
    /// Has the system ask for `asked`, then calls `done` on the UI thread with the ones
    /// it allowed. Called only after [`First::System`].
    fn ask_system(&self, asked: &[SitePermission], done: Box<dyn FnOnce(Vec<SitePermission>)>) {
        let _ = asked;
        done(Vec::new());
    }
    /// Makes sure the system has been asked for the devices behind `permissions`,
    /// then calls `done` on the UI thread. tandem calls it before it grants a site
    /// in `browser` any of them, from a click or a saved decision.
    fn before_grant(&self, browser: i32, permissions: &[SitePermission], done: Box<dyn FnOnce()>) {
        let _ = (browser, permissions);
        done();
    }
}

/// Who answers when a frame at `origin` in `browser` asks for `asked`.
fn first_for(
    installed: &Installed,
    browser: &Browser,
    origin: Option<&str>,
    asked: &[SitePermission],
) -> First {
    let page = browser
        .main_frame()
        .and_then(|f| origin_of(&CefString::from(&f.url()).to_string()));
    let same_origin = origin.is_some() && origin == page.as_deref();
    installed
        .host
        .first(browser.identifier(), same_origin, asked)
}

/// Has the system ask for `asked` and saves what it allowed for `origin`, then calls
/// `done` with that. A no is not saved: it was about tandem, not the site.
fn ask_system(
    installed: &Installed,
    origin: Option<String>,
    asked: &[SitePermission],
    done: impl FnOnce(Vec<SitePermission>) + 'static,
) {
    let store = installed.store.clone();
    let save = move |allowed: Vec<SitePermission>| {
        if let Some(origin) = origin.filter(|_| !allowed.is_empty()) {
            let permissions = allowed.clone();
            Save {
                store,
                origin,
                permissions,
            }
            .apply(true);
        }
        done(allowed);
    };
    installed.host.ask_system(asked, Box::new(save));
}

/// Runs `grant` once the host has asked the system for `permissions`, or at once
/// when no host is installed.
pub(crate) fn grant_after_system(
    browser: i32,
    permissions: &[SitePermission],
    grant: impl FnOnce() + 'static,
) {
    match installed() {
        Some(installed) => installed
            .host
            .before_grant(browser, permissions, Box::new(grant)),
        None => grant(),
    }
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

/// The host to ask the human through for `browser`, or `None` if nothing can be asked.
///
/// A closing page asks nothing. CEF runs its `beforeunload` again as its view is freed,
/// so a request can arrive with no view left to draw over and nobody to answer it.
/// Every request that ends in [`present`] starts here, and answers the page itself on
/// `None`, so the page never waits.
fn host_for(browser: &Browser) -> Option<Rc<Installed>> {
    if host_view::is_closing(browser) {
        let has_view = host_view::of(browser).is_some();
        tracing::info!(
            browser = browser.identifier(),
            has_view,
            "page is closing. it asks nothing"
        );
        return None;
    }
    installed()
}

/// Declines everything `browser` still asks and takes it off screen, as it is closing.
pub(crate) fn page_closing(browser: i32) {
    let ids: Vec<PromptId> = PENDING.with(|p| {
        let pending = p.borrow();
        let ours = pending.iter().filter(|(_, e)| e.browser == browser);
        ours.map(|(id, _)| *id).collect()
    });
    let host = installed();
    for id in ids {
        complete(id, None);
        if let Some(installed) = &host {
            installed.host.dismiss(id);
        }
    }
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
        /// Every permission behind `granted` and `asked`.
        permissions: Vec<SitePermission>,
        save: Option<Save>,
    },
    Permission {
        callback: PermissionPromptCallback,
        /// A saved decision already denies part of the request.
        denied: bool,
        /// Every permission in the request.
        permissions: Vec<SitePermission>,
        save: Option<Save>,
    },
    Login(AuthCallback),
    OpenApp(String),
    /// Hands the choice on. `None` means the human never answered.
    Choose(Box<dyn FnOnce(Option<Chosen>)>),
}

impl Callback {
    /// Answers the page in `browser`. `None` means the human never answered. The strings are the
    /// prompt's fields, in order.
    fn finish(self, browser: i32, answer: Option<(bool, &[String])>) {
        let accepted = answer.is_some_and(|(ok, _)| ok);
        let field = |i: usize| {
            answer
                .and_then(|(_, f)| f.get(i))
                .map_or("", String::as_str)
        };
        match self {
            Self::Choose(on_choice) => {
                on_choice(answer.map(|(ok, _)| if ok { Chosen::Accept } else { Chosen::Decline }))
            }
            Self::Dialog(callback) => {
                callback.cont(i32::from(accepted), Some(&CefString::from(field(0))));
            }
            Self::Login(callback) if accepted => {
                callback.cont(
                    Some(&CefString::from(field(0))),
                    Some(&CefString::from(field(1))),
                );
            }
            Self::Login(callback) => callback.cancel(),
            Self::OpenApp(url) => {
                if accepted {
                    requests::open_in_app(&url);
                }
            }
            Self::Media {
                callback,
                granted,
                asked,
                permissions,
                save,
            } => {
                if let (Some(save), Some(_)) = (save, answer) {
                    save.apply(accepted);
                }
                let bits = granted | if accepted { asked } else { 0 };
                if bits == 0 {
                    callback.cancel();
                } else {
                    grant_after_system(browser, &permissions, move || callback.cont(bits));
                }
            }
            Self::Permission {
                callback,
                denied,
                permissions,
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
                if result == PermissionRequestResult::ACCEPT {
                    grant_after_system(browser, &permissions, move || callback.cont(result));
                } else {
                    callback.cont(result);
                }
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
    /// Accepts or declines. `fields` holds what was typed in each field, in order.
    pub fn answer(self, accepted: bool, fields: &[String]) {
        complete(self.id, Some((accepted, fields)));
    }

    /// Chooses the prompt's row at `index`. On a prompt without rows it accepts.
    pub fn pick(self, index: usize) {
        match take(self.id) {
            Some((_, Callback::Choose(on_choice))) => on_choice(Some(Chosen::Row(index))),
            Some((browser, callback)) => callback.finish(browser, Some((true, &[]))),
            None => {}
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        complete(self.id, None);
    }
}

/// True while a JavaScript dialog waits on `browser`. The page's renderer is held
/// until it is answered, so the hang watch does not count that time.
pub(crate) fn has_dialog(browser: i32) -> bool {
    PENDING.with(|p| {
        p.borrow()
            .values()
            .any(|e| e.browser == browser && e.is_dialog)
    })
}

/// Removes a pending prompt. Returns its browser and callback, after letting the agent resume.
/// Returns `None` once the thread's locals are being torn down, as at exit, when a
/// [`Reply`] held in another thread local can drop after `PENDING` is gone.
fn take(id: PromptId) -> Option<(i32, Callback)> {
    let entry = PENDING
        .try_with(|p| p.borrow_mut().remove(&id))
        .ok()
        .flatten()?;
    if let Some(attention) = entry.attention {
        attention(Attention::Resolved);
    }
    Some((entry.browser, entry.callback?))
}

fn complete(id: PromptId, answer: Option<(bool, &[String])>) {
    if let Some((browser, callback)) = take(id) {
        callback.finish(browser, answer);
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
    copy: Copy,
    /// What the agent is told when the page does not wait, in place of a pause.
    note: Option<String>,
    callback: Callback,
    cef_prompt: Option<u64>,
    owner: Option<PageOwner>,
}

fn present(installed: &Installed, new: NewPrompt) -> PromptId {
    let id = NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    // Only a prompt the page waits on pauses the agent. Anything else the agent only
    // hears about, and nothing follows when the human answers.
    let attention = match (&new.owner, new.kind.blocks_page()) {
        (Some(owner), true) => {
            (owner.attention)(Attention::Needed {
                reason: new.copy.reason.clone(),
            });
            Some(owner.attention.clone())
        }
        (Some(owner), false) => {
            (owner.attention)(Attention::Asked {
                note: new.note.clone().unwrap_or_else(|| new.copy.reason.clone()),
            });
            None
        }
        (None, _) => None,
    };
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
        view: host_view::of(&new.browser),
        reply: Reply { id },
    });
    id
}

/// The agent driving the page, if an agent does.
pub(crate) fn owner_of(slot: &OwnerSlot) -> Option<PageOwner> {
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
