//! The agents page: one [`AgentCenter`] for the process, fed by the broker's hooks,
//! kept in the profile's history, and drawn by [`AgentsPage`].
//!
//! Everything here runs on the UI thread. The broker posts its news, steps and
//! control changes here, as it does to the windows. What the human presses on the
//! page goes back to the broker through the [`ControlReporter`], or to the window
//! that holds the tab.

use std::cell::{Cell, RefCell};
use std::time::{Duration, SystemTime};

use objc2::MainThreadMarker;
use tandem_core::agents::{AgentEvent, AgentNews};
use tandem_core::trail::Step;
use tandem_core::{AgentId, Control, TabId};
use tandem_ui_mac::mac::{AgentsAction, AgentsPage, AgentsView, TabLabel};
use tandem_ui_mac::model::agent_center::{AgentCenter, KEEP_DAYS, MAX_EARLIER, Write};

use crate::control::ControlReporter;

/// How long the page waits to draw again after a change, so a busy agent does not
/// redraw it on every step.
const REDRAW_AFTER: Duration = Duration::from_millis(250);

thread_local! {
    static CENTER: RefCell<AgentCenter> = RefCell::new(AgentCenter::default());
    static PAGE: RefCell<Option<AgentsPage>> = const { RefCell::new(None) };
    /// Keep what agents did in the profile, as Settings say.
    static KEEP: Cell<bool> = const { Cell::new(true) };
    /// Earlier tasks were read from the profile.
    static READ: Cell<bool> = const { Cell::new(false) };
    /// A redraw is on its way.
    static REDRAW: Cell<bool> = const { Cell::new(false) };
    /// Some agent waits on the human, as the windows' agents buttons show.
    static NEEDS_YOU: Cell<bool> = const { Cell::new(false) };
}

/// Builds the page and forgets tasks past [`KEEP_DAYS`]. Call once on the main
/// thread, once the history writer exists.
pub(crate) fn install(mtm: MainThreadMarker, reporter: ControlReporter) {
    let profile = tandem_core::paths::default_profile_dir();
    let page = AgentsPage::new(
        mtm,
        profile,
        crate::agents::connect_setup(),
        move |action| act(&reporter, action),
    );
    PAGE.with(|p| *p.borrow_mut() = Some(page));
    // Every window's agents button shows whether an agent waits, new ones too.
    crate::chrome::with_every_window(|chrome| chrome.set_agents_need_you(NEEDS_YOU.get()));
    if let Some(writer) = crate::chrome::history_writer() {
        let cutoff = SystemTime::now() - Duration::from_secs(KEEP_DAYS * 86_400);
        writer.forget_agent_tasks_before(cutoff);
    }
}

/// Shows the page over the window the human used last.
pub(crate) fn show() {
    let Some(host) = crate::chrome::settings_host() else {
        tracing::warn!("no window for the agents page");
        return;
    };
    read_earlier();
    let unread = CENTER.with(|c| c.borrow_mut().open());
    if let Some(key) = unread {
        read_lines(&key);
    }
    PAGE.with(|p| {
        if let Some(page) = p.borrow().as_ref() {
            CENTER.with(|c| page.show(host, &view(&c.borrow())));
        }
    });
}

/// The broker reported something about an agent.
pub(crate) fn news(news: AgentNews) {
    let agent = news.agent;
    // A new task goes to every tab the agent holds, and a new tab gets the task.
    let task_to = match &news.event {
        AgentEvent::Task { .. } => Some(None),
        AgentEvent::Holds { tab, .. } => Some(Some(*tab)),
        _ => None,
    };
    let writes = CENTER.with(|c| c.borrow_mut().news(news, SystemTime::now()));
    keep(writes);
    show_needs_you();
    if let Some(only) = task_to {
        show_task(agent, only);
    }
}

/// Shows what `agent` says it is doing on the panel of `only`, or of every tab it
/// holds.
fn show_task(agent: AgentId, only: Option<TabId>) {
    let found = CENTER.with(|c| {
        let center = c.borrow();
        let (task, tabs) = center.task_of(agent)?;
        Some((task.to_owned(), tabs))
    });
    let Some((task, tabs)) = found else {
        return;
    };
    for tab in only.map_or(tabs, |tab| vec![tab]) {
        crate::chrome::set_agent_task(tab, &task);
    }
}

/// An agent took a step in `tab`.
pub(crate) fn step(tab: TabId, step: &Step) {
    let writes = CENTER.with(|c| c.borrow_mut().step(tab, step, SystemTime::now()));
    keep(writes);
}

/// Who controls `tab` changed.
pub(crate) fn control(tab: TabId, control: &Control) {
    let writes = CENTER.with(|c| c.borrow_mut().control(tab, control, SystemTime::now()));
    keep(writes);
    show_needs_you();
}

/// Lights or clears the `needs-you` dot on every window's agents button when
/// whether any agent waits on the human changed.
fn show_needs_you() {
    let need = CENTER.with(|c| !c.borrow().needs_you().is_empty());
    if NEEDS_YOU.with(|n| n.replace(need)) == need {
        return;
    }
    crate::chrome::each_window(|chrome| chrome.set_agents_need_you(need));
}

/// Keeps agent history in the profile, or stops and forgets all of it.
pub(crate) fn set_keep(on: bool) {
    if KEEP.with(|k| k.replace(on)) == on {
        return;
    }
    if !on {
        if let Some(writer) = crate::chrome::history_writer()
            && let Err(error) = writer.clear_agent_tasks()
        {
            tracing::warn!(%error, "could not forget agent history");
        }
        CENTER.with(|c| c.borrow_mut().clear_earlier());
        READ.with(|r| r.set(false));
        tracing::info!("agent history off and forgotten");
    }
    redraw_soon();
}

/// Writes to the profile, if the human keeps agent history, and redraws soon.
fn keep(writes: Vec<Write>) {
    if writes.is_empty() {
        return;
    }
    if KEEP.with(Cell::get)
        && let Some(writer) = crate::chrome::history_writer()
    {
        for write in writes {
            match write {
                Write::Start(task) => writer.start_agent_task(task),
                Write::Line { key, line } => writer.add_agent_line(&key, line),
                Write::End { key, at, ending } => writer.end_agent_task(&key, at, ending),
            }
        }
    }
    redraw_soon();
}

/// Draws the page again shortly, if it shows. Changes in between share one draw.
fn redraw_soon() {
    let showing = PAGE.with(|p| p.borrow().as_ref().is_some_and(AgentsPage::showing));
    if !showing || REDRAW.with(|r| r.replace(true)) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("tandem-agents-redraw".to_owned())
        .spawn(|| {
            std::thread::sleep(REDRAW_AFTER);
            tandem_engine_cef::embed::post_to_ui(redraw);
        });
    if spawned.is_err() {
        REDRAW.with(|r| r.set(false));
        redraw();
    }
}

fn redraw() {
    REDRAW.with(|r| r.set(false));
    PAGE.with(|p| {
        if let Some(page) = p.borrow().as_ref() {
            CENTER.with(|c| page.refresh(&view(&c.borrow())));
        }
    });
}

/// What the page reads: the model, and each tab's label from its window.
fn view(center: &AgentCenter) -> AgentsView<'_> {
    AgentsView {
        center,
        tab: &tab_label,
        // Per-site rules for agents fill this.
        rules: &[],
    }
}

fn tab_label(tab: TabId) -> Option<TabLabel> {
    crate::chrome::with_tab(tab, |chrome| chrome.agent_tab_label(tab)).flatten()
}

/// Runs what the human pressed.
fn act(reporter: &ControlReporter, action: AgentsAction) {
    match action {
        AgentsAction::Pick(pick) => {
            let unread = CENTER.with(|c| c.borrow_mut().choose(pick));
            if let Some(key) = unread {
                read_lines(&key);
            }
            redraw();
        }
        AgentsAction::Pause(agent) => reporter.pause_agent(agent),
        AgentsAction::Resume(agent) => reporter.resume_agent(agent),
        AgentsAction::Stop(agent) => reporter.stop_agent(agent),
        AgentsAction::GoTo(tab) => {
            let shown = crate::chrome::with_tab(tab, |chrome| chrome.show_agent_tab(tab));
            if shown != Some(true) {
                tracing::info!(%tab, "the tab is gone");
            }
        }
        AgentsAction::TakeOver(tab) => set_control(tab, Control::Human),
        AgentsAction::HandBack(tab) => set_control(tab, Control::Agent),
    }
}

fn set_control(tab: TabId, to: Control) {
    crate::chrome::with_tab(tab, |chrome| chrome.set_agent_tab_control(tab, to));
}

/// Reads earlier tasks from the profile, once.
fn read_earlier() {
    if READ.with(|r| r.replace(true)) || !KEEP.with(Cell::get) {
        return;
    }
    let Some(writer) = crate::chrome::history_writer() else {
        return;
    };
    let since = SystemTime::now() - Duration::from_secs(KEEP_DAYS * 86_400);
    match writer.store().agent_tasks(since, MAX_EARLIER + 16) {
        Ok(tasks) => CENTER.with(|c| c.borrow_mut().set_earlier(tasks)),
        Err(error) => tracing::warn!(%error, "could not read agent history"),
    }
}

/// Reads an earlier task's lines from the profile.
fn read_lines(key: &str) {
    let Some(writer) = crate::chrome::history_writer() else {
        return;
    };
    match writer.store().agent_lines(key) {
        Ok(lines) => CENTER.with(|c| c.borrow_mut().set_earlier_lines(key, lines)),
        Err(error) => tracing::warn!(%error, "could not read an agent task"),
    }
}
