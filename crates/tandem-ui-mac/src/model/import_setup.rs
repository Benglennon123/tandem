//! Turning another browser's bookmarks into Pinned folders and Essentials.
//!
//! An import brings bookmarks with the folder path they sat in. Browsers wrap
//! everything in a few root folders, such as the bookmarks bar or Firefox's toolbar,
//! so a root is looked through: its own folders become Pinned folders, and the
//! loose pages of a favorites root become Essentials. Any other top-level folder,
//! such as an Arc space, becomes one Pinned folder. The human then finds their sites
//! in the sidebar, not only in the command bar.
//!
//! This is plain data with no I/O. `model::browser::imported` puts the plan into a
//! [`Browser`], and the settings import section builds it from what it read.
//!
//! [`Browser`]: super::browser::Browser

use std::collections::HashSet;

use tandem_import::Bookmark;

/// Most Pinned folders one import makes, so a big browser never floods the sidebar.
pub const MAX_FOLDERS: usize = 20;
/// Most tabs one imported folder holds.
pub const MAX_FOLDER_TABS: usize = 50;
/// Most Essentials one import adds. Matches the largest grid. The window keeps
/// what fits its shape.
pub const MAX_ESSENTIALS: usize = crate::model::MAX_ESSENTIALS;

/// Root folders whose loose pages make good Essentials, lowercased.
const FAVORITES: [&str; 5] = [
    "favorites",
    "favourites",
    "bookmarks bar",
    "bookmarks toolbar",
    "favorites bar",
];

/// Root folders that browsers make on their own, lowercased. They are looked through.
const ROOTS: [&str; 5] = [
    "bookmarks menu",
    "other bookmarks",
    "mobile bookmarks",
    "synced bookmarks",
    "unsorted bookmarks",
];

/// One page to pin or to make an Essential.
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

/// What an import adds to a window: Pinned folders and Essentials.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSetup {
    /// Folders for the Pinned section, in the browser's order.
    pub folders: Vec<SetupFolder>,
    /// Pages for the Essentials grid, in the browser's order.
    pub essentials: Vec<SetupPage>,
}

/// Where one bookmark goes.
enum Place {
    /// Into the Pinned folder with this name.
    Folder(String),
    /// Into the Essentials grid, or, when it is full, a folder named after the root.
    Essential(String),
}

impl ImportSetup {
    /// True when there is nothing to add.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.essentials.is_empty()
    }

    /// How many pinned tabs the plan holds.
    #[cfg(test)]
    #[must_use]
    pub fn pinned_count(&self) -> usize {
        self.folders.iter().map(|f| f.pages.len()).sum()
    }

    /// Plans the folders and Essentials for an import's bookmarks.
    ///
    /// Loose bookmarks outside any folder, local pages and repeats are left out.
    #[must_use]
    pub fn from_bookmarks(bookmarks: &[Bookmark]) -> Self {
        let mut setup = Self::default();
        let mut seen: HashSet<&str> = HashSet::new();
        for bookmark in bookmarks {
            if !is_web_url(&bookmark.url) {
                continue;
            }
            let Some(place) = place(&bookmark.folder) else {
                continue;
            };
            if !seen.insert(bookmark.url.as_str()) {
                continue;
            }
            let page = SetupPage {
                url: bookmark.url.clone(),
                title: bookmark.title.clone(),
            };
            match place {
                Place::Essential(_) if setup.essentials.len() < MAX_ESSENTIALS => {
                    setup.essentials.push(page);
                }
                Place::Essential(name) | Place::Folder(name) => setup.pin(name, page),
            }
        }
        setup
    }

    /// Adds `page` to the folder named `name`, making it when there is room.
    fn pin(&mut self, name: String, page: SetupPage) {
        let at = match self.folders.iter().position(|f| f.name == name) {
            Some(at) => at,
            None if self.folders.len() < MAX_FOLDERS => {
                self.folders.push(SetupFolder {
                    name,
                    pages: Vec::new(),
                });
                self.folders.len() - 1
            }
            None => return,
        };
        let folder = &mut self.folders[at];
        if folder.pages.len() < MAX_FOLDER_TABS {
            folder.pages.push(page);
        }
    }
}

/// Where a bookmark in `folder` goes, or `None` to leave it in history only.
fn place(folder: &[String]) -> Option<Place> {
    let top = folder.first().map(|f| f.trim()).filter(|f| !f.is_empty())?;
    let lower = top.to_lowercase();
    let favorite = FAVORITES.contains(&lower.as_str());
    if !favorite && !ROOTS.contains(&lower.as_str()) {
        return Some(Place::Folder(top.to_owned()));
    }
    match folder.get(1).map(|f| f.trim()).filter(|f| !f.is_empty()) {
        Some(inner) => Some(Place::Folder(inner.to_owned())),
        None if favorite => Some(Place::Essential(top.to_owned())),
        None => Some(Place::Folder(top.to_owned())),
    }
}

fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(names(&setup), ["Docs", "Other bookmarks"]);
        assert_eq!(
            setup.folders[0].pages.len(),
            2,
            "nested folders join theirs"
        );
        assert_eq!(setup.folders[1].pages.len(), 1, "repeat drops");
        assert_eq!(setup.essentials.len(), 1);
        assert_eq!(setup.essentials[0].url, "https://www.rust-lang.org/");
        assert_eq!(setup.pinned_count(), 3);
    }

    #[test]
    fn arc_spaces_become_folders_and_favorites_essentials() {
        let setup = ImportSetup::from_bookmarks(&[
            bookmark("GitHub", "https://github.com/", &["Favorites"]),
            bookmark("Linear", "https://linear.app/", &["Work"]),
            bookmark("Docs", "https://docs.rs/", &["Work", "Rust"]),
            bookmark("Figma", "https://figma.com/", &["Design"]),
        ]);
        assert_eq!(names(&setup), ["Work", "Design"]);
        assert_eq!(setup.folders[0].pages.len(), 2);
        assert_eq!(setup.essentials.len(), 1);
    }

    #[test]
    fn firefox_toolbar_pages_are_essentials() {
        let setup = ImportSetup::from_bookmarks(&[
            bookmark("Zen", "https://zen-browser.app/", &["Bookmarks toolbar"]),
            bookmark("Menu", "https://menu.test/", &["Bookmarks menu"]),
        ]);
        assert_eq!(setup.essentials[0].url, "https://zen-browser.app/");
        assert_eq!(names(&setup), ["Bookmarks menu"]);
    }

    #[test]
    fn a_full_grid_spills_into_a_folder() {
        let bookmarks: Vec<Bookmark> = (0..MAX_ESSENTIALS + 3)
            .map(|i| bookmark("P", &format!("https://p{i}.test/"), &["Favorites"]))
            .collect();
        let setup = ImportSetup::from_bookmarks(&bookmarks);
        assert_eq!(setup.essentials.len(), MAX_ESSENTIALS);
        assert_eq!(names(&setup), ["Favorites"]);
        assert_eq!(setup.folders[0].pages.len(), 3);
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
