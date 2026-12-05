//! What a relaunch must bring back, read straight from the model.

use tandem_core::{SessionId, TabId};
use tandem_ui_mac::model::{Browser, Section, Sidebar};

/// One tab as the human sees it after a relaunch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TabView {
    url: String,
    title: String,
    pinned_url: Option<String>,
}

/// Which tab a space shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// A tile in the Essentials of the space's profile, by index.
    Essential(usize),
    /// One of the space's own tabs, counting pinned tabs first.
    Own(usize),
    /// Anything else, such as an agent tab.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpaceView {
    name: String,
    profile: Option<SessionId>,
    pinned: Vec<(TabView, Option<usize>)>,
    tabs: Vec<(TabView, Option<usize>)>,
    folders: Vec<(String, Section, bool)>,
    shown: Option<Shown>,
    collapsed: [bool; 3],
}

/// Everything a relaunch must bring back, read straight from the model rather
/// than through `SavedSession`, so a capture bug cannot hide itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct View {
    spaces: Vec<SpaceView>,
    essentials: Vec<TabView>,
    profiles: Vec<(SessionId, String, Vec<TabView>)>,
    active_space: usize,
    typed: Vec<String>,
    compact: bool,
    width: f64,
}

pub(crate) fn tab_view(b: &Browser, id: TabId) -> TabView {
    let t = b.tab(id).expect("listed tab exists");
    TabView {
        url: t.url.clone(),
        title: t.title.clone(),
        pinned_url: t.pinned_url.clone(),
    }
}

pub(crate) fn view(b: &Browser, sidebar: &Sidebar) -> View {
    let spaces = b
        .spaces()
        .iter()
        .map(|s| {
            let own: Vec<TabId> = s.pinned().iter().chain(s.tabs()).copied().collect();
            // A tab with the index of its folder in the space's folders.
            let foldered = |t: TabId| {
                let folder = s
                    .folder_of(t)
                    .and_then(|f| s.folders().iter().position(|x| x.id() == f));
                (tab_view(b, t), folder)
            };
            let shown = s.active().map(|a| {
                let grid = b.essentials_of(s.profile());
                if let Some(i) = grid.iter().position(|e| *e == a) {
                    Shown::Essential(i)
                } else if let Some(i) = own.iter().position(|t| *t == a) {
                    Shown::Own(i)
                } else {
                    Shown::Other
                }
            });
            SpaceView {
                name: s.name().to_owned(),
                profile: s.profile(),
                pinned: s.pinned().iter().map(|t| foldered(*t)).collect(),
                tabs: s.tabs().iter().map(|t| foldered(*t)).collect(),
                folders: s
                    .folders()
                    .iter()
                    .map(|f| (f.name().to_owned(), f.section(), f.is_collapsed()))
                    .collect(),
                shown,
                collapsed: [Section::Pinned, Section::Tabs, Section::Agents]
                    .map(|x| s.is_collapsed(x)),
            }
        })
        .collect();
    View {
        spaces,
        essentials: b
            .essentials_of(None)
            .iter()
            .map(|t| tab_view(b, *t))
            .collect(),
        profiles: b
            .profiles()
            .list()
            .iter()
            .map(|p| {
                let grid = b.essentials_of(Some(p.session()));
                let tiles = grid.iter().map(|t| tab_view(b, *t)).collect();
                (p.session(), p.name().to_owned(), tiles)
            })
            .collect(),
        active_space: b.active_space_index(),
        typed: b.typed_urls().to_vec(),
        compact: sidebar.is_compact(),
        width: sidebar.width(),
    }
}

/// What the restored browser should look like: the original, with each space
/// that showed an agent tab, or nothing, now on its first own tab (ADR 0007).
pub(crate) fn expected(b: &Browser, sidebar: &Sidebar) -> View {
    let mut v = view(b, sidebar);
    for s in &mut v.spaces {
        let has_own = !s.pinned.is_empty() || !s.tabs.is_empty();
        if matches!(s.shown, None | Some(Shown::Other)) {
            s.shown = has_own.then_some(Shown::Own(0));
        }
    }
    v
}
