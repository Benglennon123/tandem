//! Developer tools for the visible tabs: docked beside the page or in a window of
//! their own, where the human last put them.
//!
//! The engine makes DevTools and reports them opening and closing. This places
//! them with a [`DevToolsDock`] and keeps the human's choice in
//! `<profile>/devtools.txt`. Everything runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_engine_cef::tools::{self, DevToolsEvent, PageTools};
use tandem_ui_mac::mac::DevToolsDock;
use tandem_ui_mac::model::Command;
use tandem_ui_mac::model::devtools_dock::{DockPrefs, DockSide};

/// File in the profile that holds where DevTools sit.
const FILE: &str = "devtools.txt";

struct TabTools {
    /// The tab's view, which the page fills.
    container: Retained<NSView>,
    /// None until the tab's browser arrives.
    tools: Option<PageTools>,
    /// Where the tab's DevTools sit, while open.
    dock: Option<DevToolsDock>,
}

struct State {
    prefs: DockPrefs,
    path: PathBuf,
    tabs: HashMap<TabId, TabTools>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static LISTENING: Cell<bool> = const { Cell::new(false) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let state = s.get_or_insert_with(|| {
            let path = tandem_core::paths::default_profile_dir().join(FILE);
            let read = tandem_durable::read(&path, |bytes| {
                std::str::from_utf8(bytes)
                    .map(DockPrefs::parse)
                    .map_err(|e| e.to_string())
            });
            State {
                prefs: read.value.unwrap_or_default(),
                path,
                tabs: HashMap::new(),
            }
        });
        f(state)
    })
}

/// Registers a tab's view, which its page fills.
pub(crate) fn attach(tab: TabId, container: &NSView) {
    with_state(|s| {
        s.tabs.insert(
            tab,
            TabTools {
                container: container.retain(),
                tools: None,
                dock: None,
            },
        );
    });
}

/// The tab's browser arrived. DevTools can open for it from now on.
pub(crate) fn set_tools(tab: TabId, tools: PageTools) {
    if !LISTENING.replace(true) {
        tools::set_dev_tools_listener(heard);
    }
    with_state(|s| {
        if let Some(t) = s.tabs.get_mut(&tab) {
            t.tools = Some(tools);
        }
    });
}

/// Forgets a tab whose page went. Its DevTools close with the page.
pub(crate) fn detach(tab: TabId) {
    let gone = with_state(|s| s.tabs.remove(&tab));
    drop(gone);
}

/// Runs a DevTools command on a tab. Returns false for any other command.
pub(crate) fn command(tab: TabId, command: Command) -> bool {
    let Some(tools) = with_state(|s| s.tabs.get(&tab).and_then(|t| t.tools.clone())) else {
        return matches!(
            command,
            Command::DevTools | Command::DevConsole | Command::MoveDevTools
        );
    };
    match command {
        Command::DevTools => tools.toggle_dev_tools(),
        Command::DevConsole => tools.show_console(),
        Command::MoveDevTools => {
            if !move_dock(tab) {
                tools.show_dev_tools();
            }
        }
        _ => return false,
    }
    true
}

/// Moves a tab's open DevTools to the next side, and keeps that choice. False
/// when its DevTools are closed.
fn move_dock(tab: TabId) -> bool {
    with_state(|s| {
        let Some(dock) = s.tabs.get(&tab).and_then(|t| t.dock.as_ref()) else {
            return false;
        };
        let side = dock.side().next();
        dock.set_side(side, s.prefs.size_for(side));
        s.prefs.side = side;
        save(&s.prefs, &s.path);
        tracing::info!(side = side.name(), "devtools moved");
        true
    })
}

fn heard(event: DevToolsEvent) {
    match event {
        DevToolsEvent::Opened { inspected, view } => opened(inspected, &view),
        DevToolsEvent::Closed { inspected } => closed(inspected),
    }
}

/// Places DevTools that just opened, or brings open ones forward.
fn opened(inspected: i32, view: &NSView) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    with_state(|s| {
        let prefs = s.prefs;
        let Some((tab, t)) = s.tabs.iter_mut().find(|(_, t)| {
            t.tools
                .as_ref()
                .is_some_and(|tools| tools.id() == inspected)
        }) else {
            return;
        };
        if let Some(dock) = &t.dock {
            dock.bring_forward();
            return;
        }
        let Some(page) = t.tools.as_ref().and_then(PageTools::page_view) else {
            return;
        };
        let tab = *tab;
        t.dock = Some(DevToolsDock::new(
            mtm,
            &t.container,
            &page,
            view,
            prefs.side,
            prefs.size_for(prefs.side),
            resized,
            move || window_closed(tab),
        ));
    });
}

/// DevTools closed. Gives their tab's page the whole view again.
fn closed(inspected: i32) {
    let dock = with_state(|s| {
        s.tabs
            .values_mut()
            .find(|t| {
                t.tools
                    .as_ref()
                    .is_some_and(|tools| tools.id() == inspected)
            })
            .and_then(|t| t.dock.take())
    });
    // Dropped outside the state, as it closes a window.
    drop(dock);
}

/// The human dragged docked DevTools to a new size.
fn resized(side: DockSide, size: f64) {
    with_state(|s| {
        s.prefs.set_size(side, size);
        save(&s.prefs, &s.path);
    });
}

/// The human closed the DevTools window. Close the DevTools in it.
fn window_closed(tab: TabId) {
    let tools = with_state(|s| s.tabs.get(&tab).and_then(|t| t.tools.clone()));
    if let Some(tools) = tools {
        tools.close_dev_tools();
    }
}

fn save(prefs: &DockPrefs, path: &Path) {
    if let Err(err) = tandem_durable::write(path, prefs.to_text().as_bytes()) {
        tracing::warn!(path = %path.display(), %err, "could not save where devtools sit");
    }
}
