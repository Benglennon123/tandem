//! DevTools for the visible tabs, docked over the tab or in a window of their own,
//! as Chrome's are.
//!
//! The engine makes DevTools as Chrome's own frontend, which docks itself and has
//! its own dock menu and device toolbar. It reports where the frontend wants the
//! page and whether it is docked. This places them with a [`DevToolsDock`].
//! Everything runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_engine_cef::tools::{self, DevToolsEvent, PageTools};
use tandem_ui_mac::mac::DevToolsDock;
use tandem_ui_mac::model::Command;

struct TabTools {
    /// The tab's view, which the page fills.
    container: Retained<NSView>,
    /// None until the tab's browser arrives.
    tools: Option<PageTools>,
    /// The tab's DevTools, while open.
    dock: Option<DevToolsDock>,
}

thread_local! {
    static TABS: RefCell<HashMap<TabId, TabTools>> = RefCell::new(HashMap::new());
    static LISTENING: Cell<bool> = const { Cell::new(false) };
}

fn with_tabs<R>(f: impl FnOnce(&mut HashMap<TabId, TabTools>) -> R) -> R {
    TABS.with(|t| f(&mut t.borrow_mut()))
}

/// Registers a tab's view, which its page fills.
pub(crate) fn attach(tab: TabId, container: &NSView) {
    let old = with_tabs(|tabs| {
        tabs.insert(
            tab,
            TabTools {
                container: container.retain(),
                tools: None,
                dock: None,
            },
        )
    });
    drop(old);
}

/// The tab's browser arrived. DevTools can open for it from now on. A new browser
/// in the same tab starts without them.
pub(crate) fn set_tools(tab: TabId, tools: PageTools) {
    if !LISTENING.replace(true) {
        tools::set_dev_tools_listener(heard);
    }
    let old = with_tabs(|tabs| {
        let t = tabs.get_mut(&tab)?;
        t.tools = Some(tools);
        t.dock.take()
    });
    drop(old);
}

/// Forgets a tab whose page went. Its DevTools close with the page.
pub(crate) fn detach(tab: TabId) {
    let gone = with_tabs(|tabs| tabs.remove(&tab));
    drop(gone);
}

/// True while the tab's page has DevTools open, docked or in their own window.
pub(crate) fn is_open(tab: TabId) -> bool {
    with_tabs(|tabs| {
        tabs.get(&tab)
            .and_then(|t| t.tools.as_ref())
            .is_some_and(PageTools::has_dev_tools)
    })
}

/// Runs a DevTools command on a tab. Returns false for any other command.
pub(crate) fn command(tab: TabId, command: Command) -> bool {
    if !matches!(command, Command::DevTools | Command::DevConsole) {
        return false;
    }
    let tools = with_tabs(|tabs| tabs.get(&tab).and_then(|t| t.tools.clone()));
    match (command, tools) {
        (Command::DevTools, Some(tools)) => tools.toggle_dev_tools(),
        (Command::DevConsole, Some(tools)) => tools.show_console(),
        _ => {}
    }
    true
}

fn heard(event: DevToolsEvent) {
    match event {
        DevToolsEvent::Opened { inspected, view } => opened(inspected, &view),
        DevToolsEvent::Closed { inspected } => {
            let dock = with_tab_of(inspected, |_, t| t.dock.take()).flatten();
            // Dropped outside the tabs, as it may close a window.
            drop(dock);
        }
        DevToolsEvent::PageBounds { inspected, bounds } => {
            with_tab_of(inspected, |_, t| {
                if let Some(dock) = &t.dock {
                    dock.set_page_bounds(bounds.x, bounds.y, bounds.width, bounds.height);
                }
            });
        }
        DevToolsEvent::Docked { inspected, docked } => {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            with_tab_of(inspected, |_, t| {
                if let Some(dock) = &t.dock {
                    dock.set_docked(mtm, docked);
                }
            });
        }
        DevToolsEvent::OpenUrl { inspected, url } => {
            if let Some(tab) = with_tab_of(inspected, |tab, _| tab) {
                crate::chrome::with_tab(tab, |chrome| chrome.open_tab(&url));
            }
        }
    }
}

/// Runs `f` on the tab whose page has this browser ID.
fn with_tab_of<R>(inspected: i32, f: impl FnOnce(TabId, &mut TabTools) -> R) -> Option<R> {
    with_tabs(|tabs| {
        let (tab, t) = tabs.iter_mut().find(|(_, t)| {
            t.tools
                .as_ref()
                .is_some_and(|tools| tools.id() == inspected)
        })?;
        Some(f(*tab, t))
    })
}

/// Places DevTools that just opened, or brings open ones forward.
fn opened(inspected: i32, view: &NSView) {
    with_tab_of(inspected, |tab, t| {
        if let Some(dock) = &t.dock {
            dock.bring_forward();
            return;
        }
        let Some(page) = t.tools.as_ref().and_then(PageTools::page_view) else {
            return;
        };
        t.dock = Some(DevToolsDock::new(&t.container, &page, view, move || {
            window_closed(tab);
        }));
    });
}

/// The human closed the DevTools window. Close the DevTools in it.
fn window_closed(tab: TabId) {
    let tools = with_tabs(|tabs| tabs.get(&tab).and_then(|t| t.tools.clone()));
    if let Some(tools) = tools {
        tools.close_dev_tools();
    }
}
