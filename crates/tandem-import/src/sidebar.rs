//! Another browser's sidebar as plain data: the tiles shown above every space,
//! and each space's pinned tabs.
//!
//! Arc and Zen fill it, so tandem can make the same spaces and Essentials. It
//! also becomes bookmarks, so the pages show up in the command bar's search.

use serde::{Deserialize, Serialize};

use crate::Bookmark;

/// The tiles and spaces another browser's sidebar held.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedSidebar {
    /// Tiles shown above every space: Arc's Favorites, Zen's Essentials. In order.
    /// Their `folder` is empty.
    pub essentials: Vec<Bookmark>,
    /// Spaces, in the order the sidebar showed them.
    pub spaces: Vec<ImportedSpace>,
}

/// One space and its pinned tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedSpace {
    /// Its name. May be empty.
    pub name: String,
    /// Its pinned tabs, in order. A `folder` is the path inside the space,
    /// outermost first, and empty for a tab outside any folder.
    pub pinned: Vec<Bookmark>,
}

impl ImportedSidebar {
    /// True when it holds no tiles and no spaces.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.essentials.is_empty() && self.spaces.is_empty()
    }

    /// Keeps only pages whose URL passes `keep`, and drops spaces left with no
    /// name and no pages.
    pub(crate) fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.essentials.retain(|b| keep(&b.url));
        for space in &mut self.spaces {
            space.pinned.retain(|b| keep(&b.url));
        }
        self.spaces
            .retain(|s| !s.name.trim().is_empty() || !s.pinned.is_empty());
    }

    /// Adds another profile's sidebar after this one.
    pub(crate) fn extend(&mut self, other: Self) {
        self.essentials.extend(other.essentials);
        self.spaces.extend(other.spaces);
    }

    /// The sidebar as bookmarks: the tiles in a folder named `tiles`, then each
    /// space's pinned tabs under the space's name.
    pub(crate) fn bookmarks(&self, tiles: &str) -> Vec<Bookmark> {
        let mut out = Vec::new();
        for tile in &self.essentials {
            out.push(Bookmark {
                folder: vec![tiles.to_owned()],
                ..tile.clone()
            });
        }
        for space in &self.spaces {
            let name = space.name.trim();
            for pin in &space.pinned {
                let mut folder: Vec<String> = (!name.is_empty())
                    .then(|| name.to_owned())
                    .into_iter()
                    .collect();
                folder.extend(pin.folder.iter().cloned());
                out.push(Bookmark {
                    folder,
                    ..pin.clone()
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(url: &str, folder: &[&str]) -> Bookmark {
        Bookmark {
            title: String::new(),
            url: url.into(),
            folder: folder.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    #[test]
    fn bookmarks_put_tiles_first_then_each_space() {
        let sidebar = ImportedSidebar {
            essentials: vec![mark("https://mail.test/", &[])],
            spaces: vec![
                ImportedSpace {
                    name: " Work ".into(),
                    pinned: vec![mark("https://a.test/", &["Docs"])],
                },
                ImportedSpace {
                    name: String::new(),
                    pinned: vec![mark("https://b.test/", &[])],
                },
            ],
        };
        let folders: Vec<(String, Vec<String>)> = sidebar
            .bookmarks("Favorites")
            .into_iter()
            .map(|b| (b.url, b.folder))
            .collect();
        assert_eq!(
            folders,
            [
                ("https://mail.test/".into(), vec!["Favorites".into()]),
                ("https://a.test/".into(), vec!["Work".into(), "Docs".into()]),
                ("https://b.test/".into(), vec![]),
            ]
        );
    }

    #[test]
    fn retain_drops_pages_and_unnamed_empty_spaces() {
        let mut sidebar = ImportedSidebar {
            essentials: vec![mark("arc://settings", &[]), mark("https://mail.test/", &[])],
            spaces: vec![
                ImportedSpace {
                    name: "Empty".into(),
                    pinned: Vec::new(),
                },
                ImportedSpace {
                    name: " ".into(),
                    pinned: vec![mark("file:///tmp/a.html", &[])],
                },
            ],
        };
        sidebar.retain(|url| url.starts_with("https://"));
        assert_eq!(sidebar.essentials.len(), 1);
        let names: Vec<&str> = sidebar.spaces.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Empty"], "a named space stays, even with no pages");
    }
}
