//! Turning another browser's bookmarks into Pinned folders.
//!
//! An import brings bookmarks with the folder path they sat in. Browsers wrap
//! everything in a few root folders, such as the bookmarks bar or Firefox's toolbar,
//! so a root is looked through: its own folders become Pinned folders, and its
//! loose pages become one folder named after it. Any other top-level folder, such
//! as an Arc space, a Zen workspace or Zen's Essentials, becomes one Pinned folder. The human then finds their sites in
//! the sidebar, not only in the command bar.
//!
//! An import never fills the Essentials grid. The human picks Essentials
//! themselves, in the welcome or from a tab's menu.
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

/// What an import adds to a window: Pinned folders.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSetup {
    /// Folders for the Pinned section, in the browser's order.
    pub folders: Vec<SetupFolder>,
}

impl ImportSetup {
    /// True when there is nothing to add.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// How many pinned tabs the plan holds.
    #[cfg(test)]
    #[must_use]
    pub fn pinned_count(&self) -> usize {
        self.folders.iter().map(|f| f.pages.len()).sum()
    }

    /// Plans the folders for an import's bookmarks.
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
            let Some(folder) = folder(&bookmark.folder) else {
                continue;
            };
            if !seen.insert(bookmark.url.as_str()) {
                continue;
            }
            let page = SetupPage {
                url: bookmark.url.clone(),
                title: bookmark.title.clone(),
            };
            setup.pin(folder, page);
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

    #[test]
    fn zen_essentials_and_workspaces_become_folders() {
        let setup = ImportSetup::from_bookmarks(&[
            bookmark("Mail", "https://mail.test/", &["Essentials"]),
            bookmark("News", "https://news.test/", &["Work", "Reading"]),
            bookmark("Rust", "https://www.rust-lang.org/", &["Bookmarks toolbar"]),
            bookmark("Again", "https://news.test/", &["Bookmarks toolbar"]),
        ]);
        assert_eq!(names(&setup), ["Essentials", "Work", "Bookmarks toolbar"]);
        assert_eq!(
            setup.pinned_count(),
            3,
            "a pinned tab wins over its bookmark"
        );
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
