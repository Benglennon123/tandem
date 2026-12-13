//! Turning another browser's sidebar and bookmarks into spaces, Essentials and
//! Pinned folders.
//!
//! Arc and Zen bring their sidebar. Each of its spaces becomes a tandem space of
//! the same name, with its pinned tabs and folders in Pinned. Arc's Favorites and
//! Zen's Essentials become Essentials, so the human lands in the sidebar they left.
//!
//! Other bookmarks come with the folder path they sat in. Browsers wrap
//! everything in a few root folders, such as the bookmarks bar or Firefox's toolbar,
//! so a root is looked through: its own folders become Pinned folders, and its
//! loose pages become one folder named after it. Any other top-level folder
//! becomes one Pinned folder. The human then finds their sites in the sidebar,
//! not only in the command bar.
//!
//! This is plain data with no I/O. `model::browser::imported` puts the plan into a
//! [`Browser`], and the settings import section builds it from what it read.
//!
//! [`Browser`]: super::browser::Browser

use std::collections::HashSet;

use tandem_import::{Bookmark, Imported};

/// Most spaces one import makes.
pub const MAX_SPACES: usize = 12;
/// Most Pinned folders one import makes, so a big browser never floods the sidebar.
pub const MAX_FOLDERS: usize = 20;
/// Most tabs one imported folder holds.
pub const MAX_FOLDER_TABS: usize = 50;
/// Root folders that browsers make on their own, lowercased. They are looked through.
const ROOTS: [&str; 10] = [
    "favorites",
    "favourites",
    "bookmarks bar",
    "bookmarks toolbar",
    "favorites bar",
    "bookmarks menu",
    "other bookmarks",
    "mobile bookmarks",
    "synced bookmarks",
    "unsorted bookmarks",
];

/// One page to pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupPage {
    /// The page's URL.
    pub url: String,
    /// Its title. May be empty.
    pub title: String,
}

/// One folder to make in the Pinned section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupFolder {
    /// The folder's name, as the other browser showed it.
    pub name: String,
    /// Its pages, in the browser's order.
    pub pages: Vec<SetupPage>,
}

/// One space to make, or to add to when one of the same name exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupSpace {
    /// The space's name, as the other browser showed it. May be empty.
    pub name: String,
    /// Pinned tabs outside any folder, in order.
    pub pages: Vec<SetupPage>,
    /// Folders for its Pinned section, in order.
    pub folders: Vec<SetupFolder>,
}

/// What an import adds to a window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSetup {
    /// Tiles for the Essentials grid, in order.
    pub essentials: Vec<SetupPage>,
    /// Spaces, in the browser's order.
    pub spaces: Vec<SetupSpace>,
    /// Folders for the Pinned section of the space showing, in the browser's order.
    pub folders: Vec<SetupFolder>,
}

impl ImportSetup {
    /// True when there is nothing to add.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.essentials.is_empty() && self.spaces.is_empty() && self.folders.is_empty()
    }

    /// How many pinned tabs the plan holds, Essentials left out.
    #[cfg(test)]
    #[must_use]
    pub fn pinned_count(&self) -> usize {
        let in_spaces: usize = self
            .spaces
            .iter()
            .map(|s| s.pages.len() + s.folders.iter().map(|f| f.pages.len()).sum::<usize>())
            .sum();
        in_spaces + self.folders.iter().map(|f| f.pages.len()).sum::<usize>()
    }

    /// Plans what an import adds: its sidebar first, then Pinned folders for
    /// the bookmarks the sidebar does not hold.
    #[must_use]
    pub fn from_import(data: &Imported) -> Self {
        let mut setup = Self::default();
        let mut seen: HashSet<&str> = HashSet::new();
        for tile in &data.sidebar.essentials {
            if is_web_url(&tile.url) && seen.insert(tile.url.as_str()) {
                setup.essentials.push(page(tile));
            }
        }
        for space in &data.sidebar.spaces {
            let at = match setup
                .spaces
                .iter()
                .position(|s| same_name(&s.name, &space.name))
            {
                Some(at) => at,
                None if setup.spaces.len() < MAX_SPACES => {
                    setup.spaces.push(SetupSpace {
                        name: space.name.trim().to_owned(),
                        pages: Vec::new(),
                        folders: Vec::new(),
                    });
                    setup.spaces.len() - 1
                }
                None => continue,
            };
            let target = &mut setup.spaces[at];
            for pin in &space.pinned {
                if !is_web_url(&pin.url) || !seen.insert(pin.url.as_str()) {
                    continue;
                }
                match pin
                    .folder
                    .first()
                    .map(|f| f.trim())
                    .filter(|f| !f.is_empty())
                {
                    Some(name) => pin_into(&mut target.folders, name.to_owned(), page(pin)),
                    None if target.pages.len() < MAX_FOLDER_TABS => target.pages.push(page(pin)),
                    None => {}
                }
            }
        }
        setup.add_bookmarks(&data.bookmarks, &mut seen);
        setup
    }

    /// Plans the folders for bookmarks alone.
    #[cfg(test)]
    #[must_use]
    fn from_bookmarks(bookmarks: &[Bookmark]) -> Self {
        let mut setup = Self::default();
        setup.add_bookmarks(bookmarks, &mut HashSet::new());
        setup
    }

    /// Adds Pinned folders for `bookmarks` not in `seen`.
    ///
    /// Loose bookmarks outside any folder, local pages and repeats are left out.
    fn add_bookmarks<'a>(&mut self, bookmarks: &'a [Bookmark], seen: &mut HashSet<&'a str>) {
        for bookmark in bookmarks {
            if !is_web_url(&bookmark.url) {
                continue;
            }
            let Some(folder) = folder(&bookmark.folder) else {
                continue;
            };
            if !seen.insert(bookmark.url.as_str()) {
                continue;
            }
            pin_into(&mut self.folders, folder, page(bookmark));
        }
    }
}

/// Adds `page` to the folder named `name` in `folders`, making it when there is room.
fn pin_into(folders: &mut Vec<SetupFolder>, name: String, page: SetupPage) {
    let at = match folders.iter().position(|f| f.name == name) {
        Some(at) => at,
        None if folders.len() < MAX_FOLDERS => {
            folders.push(SetupFolder {
                name,
                pages: Vec::new(),
            });
            folders.len() - 1
        }
        None => return,
    };
    let folder = &mut folders[at];
    if folder.pages.len() < MAX_FOLDER_TABS {
        folder.pages.push(page);
    }
}

fn page(bookmark: &Bookmark) -> SetupPage {
    SetupPage {
        url: bookmark.url.clone(),
        title: bookmark.title.clone(),
    }
}

/// True when two space names are the same, ignoring case and spaces around them.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The Pinned folder a bookmark in `folder` goes to, or `None` to leave it in
/// history only.
fn folder(folder: &[String]) -> Option<String> {
    let top = folder.first().map(|f| f.trim()).filter(|f| !f.is_empty())?;
    if !ROOTS.contains(&top.to_lowercase().as_str()) {
        return Some(top.to_owned());
    }
    let inner = folder.get(1).map(|f| f.trim()).filter(|f| !f.is_empty());
    Some(inner.unwrap_or(top).to_owned())
}

fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_import::{ImportedSidebar, ImportedSpace};

    fn bookmark(title: &str, url: &str, folder: &[&str]) -> Bookmark {
        Bookmark {
            title: title.into(),
            url: url.into(),
            folder: folder.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    fn names(setup: &ImportSetup) -> Vec<&str> {
        setup.folders.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn folders_in_the_bookmarks_bar_become_pinned_folders() {
        let setup = ImportSetup::from_bookmarks(&[
            bookmark("Rust", "https://www.rust-lang.org/", &["Bookmarks bar"]),
            bookmark("objc2", "https://docs.rs/objc2", &["Bookmarks bar", "Docs"]),
            bookmark(
                "Deep",
                "https://deep.test/",
                &["Bookmarks bar", "Docs", "More"],
            ),
            bookmark("Later", "https://later.test/", &["Other bookmarks"]),
            bookmark("Loose", "https://loose.test/", &[]),
            bookmark("Local", "file:///tmp/a.html", &["Bookmarks bar", "Docs"]),
            bookmark("Again", "https://docs.rs/objc2", &["Other bookmarks"]),
        ]);
        assert_eq!(names(&setup), ["Bookmarks bar", "Docs", "Other bookmarks"]);
        assert_eq!(setup.folders[0].pages.len(), 1, "loose pages get their own");
        assert_eq!(
            setup.folders[1].pages.len(),
            2,
            "nested folders join theirs"
        );
        assert_eq!(setup.folders[2].pages.len(), 1, "repeat drops");
        assert_eq!(setup.pinned_count(), 4);
    }

    #[test]
    fn arc_spaces_and_favorites_become_folders() {
        let setup = ImportSetup::from_bookmarks(&[
            bookmark("GitHub", "https://github.com/", &["Favorites"]),
            bookmark("Linear", "https://linear.app/", &["Work"]),
            bookmark("Docs", "https://docs.rs/", &["Work", "Rust"]),
            bookmark("Figma", "https://figma.com/", &["Design"]),
        ]);
        assert_eq!(names(&setup), ["Favorites", "Work", "Design"]);
        assert_eq!(setup.folders[1].pages.len(), 2);
    }

    fn space(name: &str, pinned: Vec<Bookmark>) -> ImportedSpace {
        ImportedSpace {
            name: name.into(),
            pinned,
        }
    }

    fn arc() -> Imported {
        let sidebar = ImportedSidebar {
            essentials: vec![
                bookmark("Mail", "https://mail.test/", &[]),
                bookmark("Settings", "arc://settings", &[]),
            ],
            spaces: vec![
                space(
                    "Work",
                    vec![
                        bookmark("Linear", "https://linear.app/", &[]),
                        bookmark("Docs", "https://docs.rs/", &["Rust", "Deep"]),
                    ],
                ),
                space(" work ", vec![bookmark("CI", "https://ci.test/", &[])]),
                space(
                    "Home",
                    vec![bookmark("Mail again", "https://mail.test/", &[])],
                ),
            ],
        };
        Imported {
            bookmarks: vec![
                bookmark("Mail", "https://mail.test/", &["Favorites"]),
                bookmark("Linear", "https://linear.app/", &["Work"]),
                bookmark("Rust", "https://www.rust-lang.org/", &["Bookmarks bar"]),
            ],
            history: Vec::new(),
            sidebar,
        }
    }

    #[test]
    fn a_sidebar_becomes_spaces_and_essentials() {
        let setup = ImportSetup::from_import(&arc());
        let tiles: Vec<&str> = setup.essentials.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(tiles, ["https://mail.test/"], "web pages only");
        let names: Vec<&str> = setup.spaces.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Work", "Home"], "same name, one space");
        let work = &setup.spaces[0];
        let loose: Vec<&str> = work.pages.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(loose, ["https://linear.app/", "https://ci.test/"]);
        assert_eq!(work.folders.len(), 1);
        assert_eq!(work.folders[0].name, "Rust", "nested folders flatten");
        assert!(
            setup.spaces[1].pages.is_empty(),
            "a tile is not pinned twice"
        );
    }

    #[test]
    fn bookmarks_the_sidebar_holds_are_not_pinned_again() {
        let setup = ImportSetup::from_import(&arc());
        assert_eq!(names(&setup), ["Bookmarks bar"]);
        assert_eq!(setup.pinned_count(), 4);
    }

    #[test]
    fn without_a_sidebar_bookmarks_become_folders() {
        let data = Imported {
            bookmarks: vec![bookmark(
                "Rust",
                "https://www.rust-lang.org/",
                &["Bookmarks bar"],
            )],
            ..Imported::default()
        };
        let setup = ImportSetup::from_import(&data);
        assert!(setup.spaces.is_empty() && setup.essentials.is_empty());
        assert_eq!(names(&setup), ["Bookmarks bar"]);
    }

    #[test]
    fn spaces_stop_at_the_cap() {
        let spaces = (0..MAX_SPACES + 3)
            .map(|i| space(&format!("S{i}"), Vec::new()))
            .collect();
        let data = Imported {
            sidebar: ImportedSidebar {
                essentials: Vec::new(),
                spaces,
            },
            ..Imported::default()
        };
        assert_eq!(ImportSetup::from_import(&data).spaces.len(), MAX_SPACES);
    }

    #[test]
    fn firefox_toolbar_pages_are_pinned() {
        let setup = ImportSetup::from_bookmarks(&[
            bookmark("Zen", "https://zen-browser.app/", &["Bookmarks toolbar"]),
            bookmark("Menu", "https://menu.test/", &["Bookmarks menu"]),
        ]);
        assert_eq!(names(&setup), ["Bookmarks toolbar", "Bookmarks menu"]);
        assert_eq!(setup.folders[0].pages[0].url, "https://zen-browser.app/");
    }

    #[test]
    fn nothing_to_add_is_empty() {
        let setup = ImportSetup::from_bookmarks(&[bookmark("Loose", "https://a.test/", &[])]);
        assert!(setup.is_empty());
        assert!(ImportSetup::from_bookmarks(&[]).is_empty());
    }

    #[test]
    fn folders_and_their_tabs_are_capped() {
        let mut bookmarks: Vec<Bookmark> = (0..MAX_FOLDER_TABS + 10)
            .map(|i| bookmark("P", &format!("https://big{i}.test/"), &["Big"]))
            .collect();
        bookmarks.extend((0..MAX_FOLDERS + 5).map(|i| {
            bookmark(
                "P",
                &format!("https://f{i}.test/"),
                &[format!("F{i}").as_str()],
            )
        }));
        let setup = ImportSetup::from_bookmarks(&bookmarks);
        assert_eq!(setup.folders[0].pages.len(), MAX_FOLDER_TABS);
        assert_eq!(setup.folders.len(), MAX_FOLDERS);
    }
}
