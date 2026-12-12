//! Tools for the human building a site, per visible tab: DevTools, docked beside
//! the page or in a window of their own, and the device view, which shows the page
//! at another screen's size, such as a phone's.
//!
//! The engine makes DevTools and reports them opening and closing, and shows the
//! page as a device when asked. This places them with a [`TabStage`] and keeps the
//! human's choices in `<profile>/devtools.txt`. Everything runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_engine_cef::tools::{self, DevToolsEvent, EmulatedAgent, Emulation, PageTools};
use tandem_ui_mac::mac::TabStage;
use tandem_ui_mac::model::Command;
use tandem_ui_mac::model::device_view::{Agent, DeviceState};
use tandem_ui_mac::model::devtools_dock::{DockPrefs, DockSide};

/// File in the profile that holds where DevTools sit and the last device.
const FILE: &str = "devtools.txt";

/// The line in [`FILE`] that holds the last device.
const DEVICE_KEY: &str = "device ";

struct TabDev {
    /// The tab's view, which the page fills.
    container: Retained<NSView>,
    /// None until the tab's browser arrives.
    tools: Option<PageTools>,
    /// DevTools and the device view, while either is shown.
    stage: Option<TabStage>,
}

impl TabDev {
    /// The tab's stage, made the first time it is needed.
    fn stage(&mut self, mtm: MainThreadMarker) -> Option<&TabStage> {
        if self.stage.is_none() {
            let page = self.tools.as_ref()?.page_view()?;
            self.stage = Some(TabStage::new(mtm, &self.container, &page));
        }
        self.stage.as_ref()
    }

    /// Lets the stage go once nothing is on it, giving the page the whole tab.
    fn drop_bare_stage(&mut self) -> Option<TabStage> {
        if self.stage.as_ref().is_some_and(TabStage::is_bare) {
            return self.stage.take();
        }
        None
    }
}

struct Prefs {
    dock: DockPrefs,
    device: DeviceState,
}

impl Prefs {
    fn parse(text: &str) -> Self {
        let device = text
            .lines()
            .find_map(|l| l.strip_prefix(DEVICE_KEY))
            .and_then(DeviceState::parse)
            .unwrap_or_default();
        Self {
            dock: DockPrefs::parse(text),
            device,
        }
    }

    fn to_text(&self) -> String {
        format!(
            "{}{DEVICE_KEY}{}\n",
            self.dock.to_text(),
            self.device.to_text()
        )
    }
}

struct State {
    prefs: Prefs,
    path: PathBuf,
    tabs: HashMap<TabId, TabDev>,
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
                    .map(Prefs::parse)
                    .map_err(|e| e.to_string())
            });
            State {
                prefs: read.value.unwrap_or_else(|| Prefs::parse("")),
                path,
                tabs: HashMap::new(),
            }
        });
        f(state)
    })
}

/// Registers a tab's view, which its page fills.
pub(crate) fn attach(tab: TabId, container: &NSView) {
    let old = with_state(|s| {
        s.tabs.insert(
            tab,
            TabDev {
                container: container.retain(),
                tools: None,
                stage: None,
            },
        )
    });
    drop(old);
}

/// The tab's browser arrived. DevTools and the device view can open for it from now
/// on. A new browser in the same tab starts with neither.
pub(crate) fn set_tools(tab: TabId, tools: PageTools) {
    if !LISTENING.replace(true) {
        tools::set_dev_tools_listener(heard);
    }
    let old = with_state(|s| {
        let t = s.tabs.get_mut(&tab)?;
        t.tools = Some(tools);
        t.stage.take()
    });
    drop(old);
}

/// Forgets a tab whose page went. Its DevTools close with the page.
pub(crate) fn detach(tab: TabId) {
    let gone = with_state(|s| s.tabs.remove(&tab));
    drop(gone);
}

/// Runs a DevTools or device view command on a tab. Returns false for any other
/// command.
pub(crate) fn command(tab: TabId, command: Command) -> bool {
    let ours = matches!(
        command,
        Command::DevTools | Command::DevConsole | Command::MoveDevTools | Command::DeviceView
    );
    if !ours {
        return false;
    }
    let Some(tools) = with_state(|s| s.tabs.get(&tab).and_then(|t| t.tools.clone())) else {
        return true;
    };
    match command {
        Command::DevTools => tools.toggle_dev_tools(),
        Command::DevConsole => tools.show_console(),
        Command::MoveDevTools => {
            if !move_dock(tab) {
                tools.show_dev_tools();
            }
        }
        Command::DeviceView => toggle_device(tab),
        _ => {}
    }
    true
}

/// Moves a tab's open DevTools to the next side, and keeps that choice. False
/// when its DevTools are closed.
fn move_dock(tab: TabId) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    with_state(|s| {
        let Some(stage) = s.tabs.get(&tab).and_then(|t| t.stage.as_ref()) else {
            return false;
        };
        let Some(side) = stage.tools_side().map(DockSide::next) else {
            return false;
        };
        stage.move_tools(mtm, side, s.prefs.dock.size_for(side));
        s.prefs.dock.side = side;
        save(&s.prefs, &s.path);
        tracing::info!(side = side.name(), "devtools moved");
        true
    })
}

/// Shows the tab's page at the last device's size, or puts it back.
fn toggle_device(tab: TabId) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let on = with_state(|s| {
        s.tabs
            .get(&tab)
            .and_then(|t| t.stage.as_ref())
            .is_some_and(|stage| stage.device().is_some())
    });
    if on {
        device_off(tab);
        return;
    }
    with_state(|s| {
        let device = s.prefs.device;
        let Some(stage) = s.tabs.get_mut(&tab).and_then(|t| t.stage(mtm)) else {
            return;
        };
        stage.show_device(
            mtm,
            device,
            move |state, scale| device_changed(tab, state, scale),
            move || device_off(tab),
        );
        tracing::info!(device = device.name(), "device view on");
    });
}

/// The human picked another size, or the page is drawn at another scale. Shows the
/// page that way and keeps the size.
fn device_changed(tab: TabId, state: DeviceState, scale: f64) {
    let tools = with_state(|s| {
        if s.prefs.device != state {
            s.prefs.device = state;
            save(&s.prefs, &s.path);
        }
        s.tabs.get(&tab).and_then(|t| t.tools.clone())
    });
    if let Some(tools) = tools {
        tools.emulate(Some(emulation(&state, scale)));
    }
}

/// Puts the tab's page back at its own size.
fn device_off(tab: TabId) {
    let (tools, stage) = with_state(|s| {
        let Some(t) = s.tabs.get_mut(&tab) else {
            return (None, None);
        };
        if let Some(stage) = &t.stage {
            stage.hide_device();
        }
        (t.tools.clone(), t.drop_bare_stage())
    });
    drop(stage);
    if let Some(tools) = tools {
        tools.emulate(None);
    }
    tracing::info!("device view off");
}

/// What the engine shows the page as, for `state` drawn at `scale`.
fn emulation(state: &DeviceState, scale: f64) -> Emulation {
    Emulation {
        width: state.width,
        height: state.height,
        scale_factor: state.scale_factor(),
        mobile: state.is_mobile(),
        agent: match state.agent() {
            Agent::Desktop => EmulatedAgent::Desktop,
            Agent::Android => EmulatedAgent::Android,
            Agent::Ios => EmulatedAgent::Ios,
        },
        scale,
    }
}

fn heard(event: DevToolsEvent) {
    match event {
        DevToolsEvent::Opened { inspected, view } => opened(inspected, &view),
        DevToolsEvent::Closed { inspected } => closed(inspected),
    }
}

/// The tab whose page has this browser ID.
fn tab_of(s: &State, inspected: i32) -> Option<TabId> {
    s.tabs
        .iter()
        .find(|(_, t)| {
            t.tools
                .as_ref()
                .is_some_and(|tools| tools.id() == inspected)
        })
        .map(|(tab, _)| *tab)
}

/// Places DevTools that just opened, or brings open ones forward.
fn opened(inspected: i32, view: &NSView) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    with_state(|s| {
        let dock = s.prefs.dock;
        let Some(tab) = tab_of(s, inspected) else {
            return;
        };
        let Some(stage) = s.tabs.get_mut(&tab).and_then(|t| t.stage(mtm)) else {
            return;
        };
        if stage.tools_side().is_some() {
            stage.bring_tools_forward();
            return;
        }
        stage.show_tools(
            mtm,
            view,
            dock.side,
            dock.size_for(dock.side),
            resized,
            move || window_closed(tab),
        );
    });
}

/// DevTools closed. Gives their tab's page its room again.
fn closed(inspected: i32) {
    let stage = with_state(|s| {
        let tab = tab_of(s, inspected)?;
        let t = s.tabs.get_mut(&tab)?;
        if let Some(stage) = &t.stage {
            stage.hide_tools();
        }
        t.drop_bare_stage()
    });
    // Dropped outside the state, as it may close a window.
    drop(stage);
}

/// The human dragged docked DevTools to a new size.
fn resized(side: DockSide, size: f64) {
    with_state(|s| {
        s.prefs.dock.set_size(side, size);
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

fn save(prefs: &Prefs, path: &Path) {
    if let Err(err) = tandem_durable::write(path, prefs.to_text().as_bytes()) {
        tracing::warn!(path = %path.display(), %err, "could not save developer tool choices");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_keep_the_dock_and_the_device() {
        let prefs = Prefs {
            dock: DockPrefs {
                side: DockSide::Bottom,
                width: 500.0,
                height: 280.0,
            },
            device: DeviceState::device(1).turned(),
        };
        let back = Prefs::parse(&prefs.to_text());
        assert_eq!(back.dock, prefs.dock);
        assert_eq!(back.device, prefs.device);
    }

    #[test]
    fn an_old_file_gets_the_first_device() {
        let back = Prefs::parse("side right\nwidth 480\nheight 320\n");
        assert_eq!(back.device, DeviceState::default());
    }
}
