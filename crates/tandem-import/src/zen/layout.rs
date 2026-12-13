//! Zen's sidebar as plain data, and turning it into bookmarks.
//!
//! Both readers, the session files and the older Places tables, fill a [`Sidebar`].
//! It becomes bookmarks the way Arc's does: Essentials in a folder named
//! "Essentials", then each workspace's pinned tabs under the workspace's name, with
//! Zen's folders nested inside.

use std::collections::{HashMap, HashSet};

use crate::Bookmark;

/// Folder name used for Zen's Essentials.
pub(super) const ESSENTIALS_FOLDER: &str = "Essentials";

/// Deepest folder nesting followed, so a damaged parent chain cannot loop.
const MAX_DEPTH: usize = 16;

/// One Zen workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Space {
    /// Its id, which tabs and pins point to.
    pub(super) id: String,
    /// Its name. May be empty.
    pub(super) name: String,
}

/// One folder of pinned tabs, or a split view inside one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Folder {
    /// Its id, which tabs point to.
    pub(super) id: String,
    /// Its name. Empty for a split view, which adds no level.
    pub(super) name: String,
    /// The folder it sits in.
    pub(super) parent: Option<String>,
}

/// One pinned tab or Essential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Pin {
    /// The page's URL.
    pub(super) url: String,
    /// Its title. May be empty.
    pub(super) title: String,
    /// The workspace it is pinned in.
    pub(super) space: Option<String>,
    /// The folder it sits in.
    pub(super) folder: Option<String>,
    /// True for an Essential, shown in every workspace.
    pub(super) essential: bool,
}

/// Zen's workspaces, folders and pinned tabs, in Zen's order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Sidebar {
    /// Workspaces, in the order the sidebar shows them.
    pub(super) spaces: Vec<Space>,
    /// Folders, in any order.
    pub(super) folders: Vec<Folder>,
    /// Pinned tabs and Essentials, in the sidebar's order.
    pub(super) pins: Vec<Pin>,
}

impl Sidebar {
    /// True when nothing was found.
    pub(super) fn is_empty(&self) -> bool {
        self.spaces.is_empty() && self.pins.is_empty()
    }

    /// The sidebar as bookmarks: Essentials first, then each workspace in order,
    /// then pins whose workspace is unknown.
    pub(super) fn bookmarks(&self) -> Vec<Bookmark> {
        let folders: HashMap<&str, &Folder> =
            self.folders.iter().map(|f| (f.id.as_str(), f)).collect();
        let known: HashSet<&str> = self.spaces.iter().map(|s| s.id.as_str()).collect();
        let mut out = Vec::with_capacity(self.pins.len());
        let essentials = self.pins.iter().filter(|p| p.essential);
        push(&mut out, essentials, Some(ESSENTIALS_FOLDER), &folders);
        for space in &self.spaces {
            let pins = self
                .pins
                .iter()
                .filter(|p| !p.essential && p.space.as_deref() == Some(space.id.as_str()));
            push(&mut out, pins, Some(space.name.trim()), &folders);
        }
        let lost = self
            .pins
            .iter()
            .filter(|p| !p.essential && p.space.as_deref().is_none_or(|s| !known.contains(s)));
        push(&mut out, lost, None, &folders);
        out
    }
}

/// Adds `pins` under `top`, each in its own folder path.
fn push<'a>(
    out: &mut Vec<Bookmark>,
    pins: impl Iterator<Item = &'a Pin>,
    top: Option<&str>,
    folders: &HashMap<&str, &Folder>,
) {
    for pin in pins {
        let mut folder: Vec<String> = top
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .into_iter()
            .collect();
        folder.extend(path(pin.folder.as_deref(), folders));
        out.push(Bookmark {
            title: pin.title.clone(),
            url: pin.url.clone(),
            folder,
        });
    }
}

/// The names of the folders from the outermost to `id`, leaving out unnamed ones.
fn path(id: Option<&str>, folders: &HashMap<&str, &Folder>) -> Vec<String> {
    let mut names = Vec::new();
    let mut next = id;
    for _ in 0..MAX_DEPTH {
        let Some(folder) = next.and_then(|id| folders.get(id)) else {
            break;
        };
        let name = folder.name.trim();
        if !name.is_empty() {
            names.push(name.to_owned());
        }
        next = folder.parent.as_deref();
    }
    names.reverse();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(url: &str, space: Option<&str>, folder: Option<&str>, essential: bool) -> Pin {
        Pin {
            url: url.into(),
            title: String::new(),
            space: space.map(Into::into),
            folder: folder.map(Into::into),
            essential,
        }
    }

    fn folder(id: &str, name: &str, parent: Option<&str>) -> Folder {
        Folder {
            id: id.into(),
            name: name.into(),
            parent: parent.map(Into::into),
        }
    }

    fn folders_of(bookmarks: &[Bookmark]) -> Vec<(&str, Vec<&str>)> {
        bookmarks
            .iter()
            .map(|b| {
                (
                    b.url.as_str(),
                    b.folder.iter().map(String::as_str).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn essentials_then_spaces_with_nested_folders() {
        let sidebar = Sidebar {
            spaces: vec![
                Space {
                    id: "s2".into(),
                    name: "Home".into(),
                },
                Space {
                    id: "s1".into(),
                    name: " Work ".into(),
                },
            ],
            folders: vec![
                folder("f1", "Docs", None),
                folder("f2", "Rust", Some("f1")),
                folder("split", "", Some("f2")),
            ],
            pins: vec![
                pin("https://a.test/", Some("s1"), None, false),
                pin("https://b.test/", Some("s1"), Some("split"), false),
                pin("https://e.test/", Some("s1"), None, true),
                pin("https://c.test/", Some("s2"), Some("f1"), false),
                pin("https://d.test/", Some("gone"), Some("f1"), false),
                pin("https://n.test/", None, None, false),
            ],
        };
        assert_eq!(
            folders_of(&sidebar.bookmarks()),
            [
                ("https://e.test/", vec!["Essentials"]),
                ("https://c.test/", vec!["Home", "Docs"]),
                ("https://a.test/", vec!["Work"]),
                ("https://b.test/", vec!["Work", "Docs", "Rust"]),
                ("https://d.test/", vec!["Docs"]),
                ("https://n.test/", vec![]),
            ]
        );
    }

    #[test]
    fn a_folder_loop_ends() {
        let sidebar = Sidebar {
            spaces: Vec::new(),
            folders: vec![folder("a", "A", Some("b")), folder("b", "B", Some("a"))],
            pins: vec![pin("https://a.test/", None, Some("a"), false)],
        };
        let bookmarks = sidebar.bookmarks();
        assert_eq!(bookmarks[0].folder.len(), MAX_DEPTH);
    }
}
