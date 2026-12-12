//! Zoom and print for the visible tabs. DevTools and the device view are in
//! [`crate::dev_stage`].
//!
//! Each tab registers here when its view is made, and hands over its page's tools
//! once the browser arrives. Zoom is remembered
//! per host in `<profile>/zoom.tsv` and applied again whenever a tab moves to
//! another host. Everything runs on the main thread.

use std::{cell::RefCell, collections::HashMap, path::PathBuf};

use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_engine_cef::tools::PageTools;
use tandem_ui_mac::mac::ZoomBadge;
use tandem_ui_mac::model::Command;
use tandem_ui_mac::model::zoom::{self, ZoomPrefs};

/// File in the profile that holds the remembered zoom levels.
const ZOOM_FILE: &str = "zoom.tsv";

struct TabTools {
    /// None until the tab's browser arrives.
    tools: Option<PageTools>,
    badge: ZoomBadge,
    /// The zoom key of the page last shown, so a same-host navigation keeps quiet.
    key: Option<String>,
}

struct State {
    prefs: ZoomPrefs,
    path: PathBuf,
    tabs: HashMap<TabId, TabTools>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let state = s.get_or_insert_with(|| {
            let path = tandem_core::paths::default_profile_dir().join(ZOOM_FILE);
            let prefs = std::fs::read_to_string(&path)
                .map(|t| ZoomPrefs::parse(&t))
                .unwrap_or_default();
            State {
                prefs,
                path,
                tabs: HashMap::new(),
            }
        });
        f(state)
    })
}

/// Registers a tab and lays the zoom indicator over its view.
pub(crate) fn attach(tab: TabId, view: &NSView, mtm: MainThreadMarker) {
    crate::dev_stage::attach(tab, view);
    let badge = ZoomBadge::new(mtm, view);
    with_state(|s| {
        s.tabs.insert(
            tab,
            TabTools {
                tools: None,
                badge,
                key: None,
            },
        );
    });
}

/// The tab's browser arrived. Its tools work from now on.
pub(crate) fn set_tools(tab: TabId, tools: PageTools) {
    crate::dev_stage::set_tools(tab, tools.clone());
    with_state(|s| {
        if let Some(t) = s.tabs.get_mut(&tab) {
            t.tools = Some(tools);
        }
    });
}

/// Forgets a closed tab.
pub(crate) fn detach(tab: TabId) {
    crate::dev_stage::detach(tab);
    with_state(|s| {
        s.tabs.remove(&tab);
    });
}

/// The tab's main frame moved. Applies the new host's remembered zoom.
pub(crate) fn address_changed(tab: TabId, url: &str) {
    with_state(|s| {
        let want = s.prefs.level_for(url);
        let Some(t) = s.tabs.get_mut(&tab) else {
            return;
        };
        let Some(tools) = &t.tools else { return };
        let key = zoom::key_for(url);
        let new_host = key != t.key;
        if tools.zoom_percent() != want {
            tools.set_zoom_percent(want);
        }
        t.key = key;
        if new_host {
            t.badge.show(want);
        }
    });
}

/// Runs a zoom, print, DevTools or add extension command on a tab. Other commands
/// are ignored.
pub(crate) fn command(tab: TabId, command: Command) {
    if crate::dev_stage::command(tab, command) {
        return;
    }
    with_state(|s| {
        let Some(t) = s.tabs.get(&tab) else {
            return;
        };
        let Some(tools) = &t.tools else { return };
        let zoom_to = |current: u32| match command {
            Command::ZoomIn => Some(zoom::zoom_in(current)),
            Command::ZoomOut => Some(zoom::zoom_out(current)),
            Command::ZoomReset => Some(zoom::DEFAULT),
            _ => None,
        };
        if let Some(percent) = zoom_to(tools.zoom_percent()) {
            tools.set_zoom_percent(percent);
            t.badge.show(percent);
            if s.prefs.set_for(&tools.url(), percent) {
                save(&s.prefs, &s.path);
            }
            return;
        }
        match command {
            Command::Print => tools.print(),
            Command::SavePdf => tools.save_pdf(),
            Command::AddExtension => crate::extensions::add_from_tab(tab, &tools.url()),
            _ => {}
        }
    });
}

fn save(prefs: &ZoomPrefs, path: &PathBuf) {
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, prefs.to_text()));
    if let Err(err) = written {
        tracing::warn!(path = %path.display(), %err, "could not save zoom levels");
    }
}
