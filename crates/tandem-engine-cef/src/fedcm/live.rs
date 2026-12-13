//! FedCM in live tabs: the switch, the prompts and the sign-in popups. UI thread only.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use cef::*;

use super::copy::{self, Choices};
use super::wire::{self, Answer, Event};
use crate::embed::{BrowserHandle, LiveBrowser, PageEvents, devtools};
use crate::prompts::{self, Chosen, PromptId, PromptKind};

/// A tab that can belong to the human.
struct Tab {
    /// Where links from its sign-in popups go.
    events: PageEvents,
    /// It is in a private window, so its sign-in popups are too.
    private: bool,
    /// The observer for its FedCM events, while FedCM is on in it.
    on: Option<Registration>,
}

thread_local! {
    /// The human's tabs, and agents' tabs that may become the human's, by browser ID.
    static TABS: RefCell<HashMap<i32, Tab>> = RefCell::new(HashMap::new());
    /// The prompt showing for each request, with the browser it shows over.
    static PROMPTS: RefCell<HashMap<i32, (i32, PromptId)>> = RefCell::new(HashMap::new());
}

/// Read once: whether this process may use FedCM at all.
static ENABLED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(super::enabled);

/// Logged once, so a run shows whether FedCM was on.
static LOGGED: AtomicBool = AtomicBool::new(false);

/// A tab arrived. Turns FedCM on if it is the human's. A tab an agent opened stays off
/// until the agent gives it to the human.
pub(crate) fn arrived(live: &LiveBrowser, events: PageEvents, private: bool, owned: bool) {
    if !*ENABLED {
        return;
    }
    if !LOGGED.swap(true, Ordering::Relaxed) {
        tracing::info!("fedcm on");
    }
    TABS.with(|t| {
        t.borrow_mut().insert(
            live.id(),
            Tab {
                events,
                private,
                on: None,
            },
        );
    });
    if owned {
        // Said out loud, so CEF counts the tab as off even before any human tab.
        if let Some(host) = live.browser.host() {
            host.send_dev_tools_message(Some(&wire::set(devtools::next_call_id(), false)));
        }
    } else {
        turn_on(live);
    }
}

fn turn_on(live: &LiveBrowser) {
    let Some(host) = live.browser.host() else {
        return;
    };
    let known = TABS.with(|t| {
        let mut tabs = t.borrow_mut();
        let Some(tab) = tabs.get_mut(&live.id()) else {
            return false;
        };
        if tab.on.is_none() {
            let mut observer = FedCmObserver::new();
            tab.on = host.add_dev_tools_message_observer(Some(&mut observer));
        }
        tab.on.is_some()
    });
    if known {
        host.send_dev_tools_message(Some(&wire::set(devtools::next_call_id(), true)));
        tracing::debug!(browser = live.id(), "fedcm on in tab");
    }
}

/// Turns FedCM off while an agent holds the tab, or on again when the tab goes to the
/// human. Call after each change of owner. The owner is read on the UI thread, so a
/// hand back that races another agent's take never leaves it on. Safe from any thread.
pub(crate) fn follow_owner(browser: &BrowserHandle) {
    if !*ENABLED {
        return;
    }
    let handle = browser.clone();
    browser.run_on_ui(move |live: &LiveBrowser| {
        if !handle.is_owned() {
            turn_on(live);
            return;
        }
        // The observer goes first, so none of the agent's DevTools traffic is read.
        TABS.with(|t| {
            if let Some(tab) = t.borrow_mut().get_mut(&live.id()) {
                tab.on = None;
            }
        });
        if let Some(host) = live.browser.host() {
            host.send_dev_tools_message(Some(&wire::set(devtools::next_call_id(), false)));
            // A chooser the human had not answered goes, and its sign-in fails, so the
            // agent finds no account to pick.
            for request in take_prompts(live.id()) {
                let message = wire::answer(devtools::next_call_id(), request, Answer::Dismiss);
                host.send_dev_tools_message(Some(&message));
            }
        }
    });
}

/// Forgets a closed browser.
pub(crate) fn forget(id: i32) {
    TABS.with(|t| t.borrow_mut().remove(&id));
    take_prompts(id);
}

/// Takes back every prompt showing over `browser`. Returns their requests.
fn take_prompts(browser: i32) -> Vec<i32> {
    let taken: Vec<(i32, PromptId)> = PROMPTS.with(|p| {
        let mut prompts = p.borrow_mut();
        let requests: Vec<i32> = prompts
            .iter()
            .filter(|(_, (b, _))| *b == browser)
            .map(|(request, _)| *request)
            .collect();
        requests
            .into_iter()
            .filter_map(|request| prompts.remove(&request).map(|(_, id)| (request, id)))
            .collect()
    });
    for (_, prompt) in &taken {
        prompts::withdraw_one(*prompt);
    }
    taken.into_iter().map(|(request, _)| request).collect()
}

fn on_message(browser: &Browser, message: &[u8]) {
    if !wire::is_event(message) {
        return;
    }
    let id = browser.identifier();
    // Only a tab FedCM is on in shows its events.
    let on = TABS.with(|t| t.borrow().get(&id).is_some_and(|tab| tab.on.is_some()));
    if !on {
        return;
    }
    match wire::read(message) {
        Some(Event::Accounts(accounts)) => {
            tracing::info!(
                browser = id,
                accounts = accounts.accounts.len(),
                active = accounts.active,
                "fedcm accounts"
            );
            let active = accounts.active;
            ask(browser, accounts.request, active, copy::accounts(&accounts));
        }
        Some(Event::Failure(notice)) => {
            tracing::info!(browser = id, "fedcm signed out of provider");
            ask(browser, notice.request, false, copy::failure(&notice));
        }
        Some(Event::Error(notice)) => {
            tracing::info!(browser = id, "fedcm sign-in failed");
            ask(browser, notice.request, false, copy::error(&notice));
        }
        Some(Event::Popup(popup)) => {
            withdraw(popup.request);
            open_popup(browser, popup.request, &popup.url);
        }
        Some(Event::Closed(request)) => withdraw(request),
        None => {}
    }
}

/// Shows `choices` for `request` over `browser`'s page, in place of the request's
/// prompt so far.
fn ask(browser: &Browser, request: i32, active: bool, choices: Choices) {
    withdraw(request);
    let Choices {
        copy,
        icon,
        rows,
        note,
        answers,
        accept,
    } = choices;
    let kind = PromptKind::SignIn {
        active,
        icon,
        rows,
        note,
    };
    let answering = browser.clone();
    let on_choice = Box::new(move |chosen: Option<Chosen>| {
        PROMPTS.with(|p| p.borrow_mut().remove(&request));
        let answer = match chosen {
            Some(Chosen::Accept) => accept,
            Some(Chosen::Row(i)) => answers.get(i).copied().unwrap_or(Answer::Dismiss),
            Some(Chosen::Decline) | None => Answer::Dismiss,
        };
        tracing::info!(browser = answering.identifier(), ?answer, "fedcm answered");
        if let Some(host) = answering.host() {
            let message = wire::answer(devtools::next_call_id(), request, answer);
            host.send_dev_tools_message(Some(&message));
        }
    });
    match prompts::ask_sign_in(browser, kind, copy, on_choice) {
        Some(prompt) => {
            let id = browser.identifier();
            PROMPTS.with(|p| p.borrow_mut().insert(request, (id, prompt)));
        }
        None => {
            // No host draws prompts, so nothing can be chosen.
            if let Some(host) = browser.host() {
                let message = wire::answer(devtools::next_call_id(), request, Answer::Dismiss);
                host.send_dev_tools_message(Some(&message));
            }
        }
    }
}

/// Takes back the prompt showing for `request`, if any.
fn withdraw(request: i32) {
    if let Some((_, prompt)) = PROMPTS.with(|p| p.borrow_mut().remove(&request)) {
        prompts::withdraw_one(prompt);
    }
}

/// Opens the identity provider's page for `request`, and tells the request which
/// page is its popup.
fn open_popup(opener: &Browser, request: i32, url: &str) {
    let tab = TABS.with(|t| {
        t.borrow()
            .get(&opener.identifier())
            .map(|tab| (tab.events.clone(), tab.private))
    });
    let Some((events, private)) = tab else {
        return;
    };
    let Some(popup) = crate::popup::open_for_sign_in(opener, url, events, private) else {
        tracing::warn!("fedcm popup could not open");
        return;
    };
    if let Some(host) = popup.host() {
        host.send_dev_tools_message(Some(&wire::popup_shown(devtools::next_call_id(), request)));
    }
}

wrap_dev_tools_message_observer! {
    struct FedCmObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(
            &self,
            browser: Option<&mut Browser>,
            message: Option<&[u8]>,
        ) -> ::std::os::raw::c_int {
            if let (Some(browser), Some(message)) = (browser, message) {
                on_message(browser, message);
            }
            // Handled: CEF need not parse it for this observer's other methods.
            1
        }
    }
}
