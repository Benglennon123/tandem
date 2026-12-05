//! Page comments in the app: one store per profile, shared by the broker and the
//! chrome, and comment mode on the human's tabs. On only with `TANDEM_COMMENTS=1` for
//! now. See `docs/adr/0058-page-comments-for-coding-agents.md`.
//!
//! The chrome turns comment mode on in a tab. The engine reports each pick, which
//! waits here, screenshot and all, until the human saves their words or closes the
//! box. A change to the store, the human's or an agent's, reaches every window so
//! its list and pins catch up. Everything here runs on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use tandem_comments::{Change, CommentStore};
use tandem_core::{CommentAuthor, NewComment, TabId};
use tandem_engine_cef::comments::human::CommentMode;
use tandem_engine_cef::comments::{CommentEvent, Picked, Pin};
use tandem_engine_cef::embed::{BrowserHandle, post_to_ui};
use tandem_ui_mac::model::page_comments::pins::PinSpec;
use tandem_ui_mac::model::page_comments::{Anchor, CommentAction, Draft};

/// The profile's comments, when they are on.
pub(crate) fn store() -> Option<Arc<CommentStore>> {
    static STORE: OnceLock<Option<Arc<CommentStore>>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            if !tandem_comments::enabled_by_env() {
                return None;
            }
            let store = CommentStore::open(&tandem_core::paths::default_profile_dir());
            tracing::info!(dir = ?store.dir(), "comments on");
            Some(Arc::new(store))
        })
        .clone()
}

/// Turns comments on in the chrome and keeps every window's list current. Call once
/// at startup on the main thread.
pub(crate) fn start() {
    let Some(store) = store() else { return };
    tandem_ui_mac::model::page_comments::set_enabled(true);
    store.subscribe(Arc::new(|change: &Change| {
        if let Change::Added(c) = change {
            let by = if c.by == CommentAuthor::Human {
                "you"
            } else {
                "agent"
            };
            tandem_telemetry::record(tandem_telemetry::Event::CommentAdded { by });
        }
        if let Change::Changed(c) = change
            && c.state == tandem_core::CommentState::Done
            && c.reply.is_some()
        {
            tandem_telemetry::record(tandem_telemetry::Event::CommentResolved);
        }
        post_to_ui(|| crate::chrome::each_window(|w| w.comments_changed()));
    }));
}

#[derive(Default)]
struct State {
    modes: HashMap<TabId, CommentMode>,
    picked: HashMap<TabId, Picked>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Turns comment mode on or off in `tab`, whose page is `browser`.
pub(crate) fn set_mode(tab: TabId, browser: Option<BrowserHandle>, on: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.picked.remove(&tab);
        if !on {
            // Dropping it turns the page's part off.
            s.modes.remove(&tab);
            return;
        }
        let Some(browser) = browser else { return };
        let mode = CommentMode::start(browser, Arc::new(move |event| heard(tab, event)));
        s.modes.insert(tab, mode);
    });
}

/// What the page said, moved to the main thread.
fn heard(tab: TabId, event: CommentEvent) {
    post_to_ui(move || {
        let Some(windows) = crate::chrome::windows_handle() else {
            return;
        };
        match event {
            CommentEvent::Picked(picked) => {
                let draft = Draft {
                    label: picked.target.label(),
                    at: Anchor {
                        view: picked.view,
                        viewport: picked.viewport,
                    },
                };
                STATE.with(|s| s.borrow_mut().picked.insert(tab, *picked));
                windows.with_tab(tab, |w| w.comment_picked(tab, draft));
            }
            CommentEvent::Showing { id, view, viewport } => {
                windows.with_tab(tab, |w| {
                    w.comment_showing(tab, id, Anchor { view, viewport })
                });
            }
            CommentEvent::Found(ids) => {
                windows.with_tab(tab, |w| w.comment_found(tab, ids));
            }
            CommentEvent::Ended => {
                STATE.with(|s| s.borrow_mut().modes.remove(&tab));
                windows.with_tab(tab, |w| w.comment_mode_ended(tab));
            }
        }
    });
}

fn with_mode(tab: TabId, f: impl FnOnce(&CommentMode)) {
    STATE.with(|s| {
        if let Some(mode) = s.borrow().modes.get(&tab) {
            f(mode);
        }
    });
}

/// Shows the chrome's pins on the page.
pub(crate) fn set_pins(tab: TabId, pins: Vec<PinSpec>) {
    let pins = pins
        .into_iter()
        .map(|p| Pin {
            id: p.id,
            label: p.label,
            target: p.target,
            fill: p.fill,
            text: p.text,
            ring: p.ring,
        })
        .collect();
    with_mode(tab, |m| m.set_pins(pins));
}

/// Scrolls to a comment's element and outlines it, or takes the outline away.
pub(crate) fn select(tab: TabId, id: Option<&str>) {
    with_mode(tab, |m| m.select(id));
}

/// The comments on the site of `url`.
pub(crate) fn for_site(url: &str) -> Vec<tandem_core::Comment> {
    let Some(store) = store() else {
        return Vec::new();
    };
    store.for_site(url).unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read comments");
        Vec::new()
    })
}

/// Keeps the human's words on the element they picked in `tab`.
pub(crate) fn save(tab: TabId, text: &str) -> Result<(), String> {
    let store = store().ok_or_else(|| "Comments are off in this tandem.".to_owned())?;
    let picked = STATE
        .with(|s| s.borrow().picked.get(&tab).cloned())
        .ok_or_else(|| "Pick an element first.".to_owned())?;
    let comment = store
        .add(NewComment {
            url: picked.url,
            title: picked.title,
            text: text.to_owned(),
            by: CommentAuthor::Human,
            target: picked.target,
            context: picked.context,
            viewport: picked.viewport,
            screenshot: picked.screenshot,
        })
        .map_err(|e| {
            let line = e.to_string();
            let mut chars = line.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect::<String>() + ".")
                .unwrap_or(line)
        })?;
    tracing::info!(%tab, id = comment.id, "comment saved");
    STATE.with(|s| s.borrow_mut().picked.remove(&tab));
    Ok(())
}

/// The human marked a comment done, opened it again, or deleted it.
pub(crate) fn act(id: &str, action: CommentAction) {
    let Some(store) = store() else { return };
    let done = match action {
        CommentAction::Done => store.resolve(id, None).map(drop),
        CommentAction::Reopen => store.reopen(id).map(drop),
        CommentAction::Delete => store.remove(id),
        _ => Ok(()),
    };
    if let Err(error) = done {
        tracing::warn!(%error, id, "comment not changed");
    }
}

/// The tab closed. Its comment mode goes with it.
pub(crate) fn detach(tab: TabId) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.modes.remove(&tab);
        s.picked.remove(&tab);
    });
}
