//! Putting an import into a window: Pinned folders and Essentials.
//!
//! `model::import_setup` plans what to add from another browser's bookmarks. This
//! file adds it: each folder becomes a folder in the active space's Pinned section,
//! and the planned pages join the Essentials grid.
//!
//! A page already pinned or in the grid is left out, so importing twice, or from
//! two browsers that share a favorites folder, adds nothing twice.

use super::{Browser, Section};
use crate::model::import_setup::ImportSetup;

/// What an import added to a window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportedCounts {
    /// Folders made in the Pinned section.
    pub folders: usize,
    /// Tabs pinned into them.
    pub pinned: usize,
    /// Tiles added to the Essentials grid.
    pub essentials: usize,
}

impl ImportedCounts {
    /// True when nothing was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Browser {
    /// Adds an import's folders to the active space's Pinned section and its pages
    /// to the Essentials grid. Returns what it added.
    pub fn apply_import(&mut self, setup: &ImportSetup) -> ImportedCounts {
        let mut counts = ImportedCounts::default();
        let space = self.active_space().id();
        for folder in &setup.folders {
            let mut ids = Vec::with_capacity(folder.pages.len());
            for page in &folder.pages {
                if self.pins_page(&page.url) {
                    continue;
                }
                if let Ok(id) = self.add_tab(
                    space,
                    Section::Pinned,
                    page.url.clone(),
                    page.title.clone(),
                    false,
                ) {
                    ids.push(id);
                }
            }
            if ids.is_empty() {
                continue;
            }
            let tabs = ids.len();
            if self
                .new_folder(&ids, Section::Pinned, Some(&folder.name))
                .ok()
                .flatten()
                .is_some()
            {
                counts.folders += 1;
                counts.pinned += tabs;
            }
        }
        for page in &setup.essentials {
            if self.has_essential(&page.url) {
                continue;
            }
            if self
                .add_essential_page(page.url.clone(), page.title.clone())
                .is_some()
            {
                counts.essentials += 1;
            }
        }
        if !counts.is_empty() {
            tracing::info!(
                folders = counts.folders,
                pinned = counts.pinned,
                essentials = counts.essentials,
                "import added to the window"
            );
        }
        counts
    }

    /// True when a page with this URL is already a pinned tab.
    fn pins_page(&self, url: &str) -> bool {
        self.tabs().any(|t| {
            t.url == url
                && self
                    .position(t.id)
                    .is_some_and(|(s, _)| s == Section::Pinned)
        })
    }

    /// True when a page with this URL is already in the Essentials grid.
    fn has_essential(&self, url: &str) -> bool {
        self.essentials()
            .iter()
            .filter_map(|id| self.tab(*id))
            .any(|t| t.url == url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::import_setup::{SetupFolder, SetupPage};

    fn page(url: &str, title: &str) -> SetupPage {
        SetupPage {
            url: url.into(),
            title: title.into(),
        }
    }

    fn setup() -> ImportSetup {
        ImportSetup {
            folders: vec![
                SetupFolder {
                    name: "Favorites".into(),
                    pages: vec![
                        page("https://github.com/", "GitHub"),
                        page("https://mail.test/", "Mail"),
                    ],
                },
                SetupFolder {
                    name: "Reading".into(),
                    pages: vec![page("https://news.test/", "News")],
                },
            ],
            essentials: vec![
                page("https://github.com/", "GitHub"),
                page("https://mail.test/", "Mail"),
            ],
        }
    }

    #[test]
    fn folders_become_pinned_folders_and_pages_become_essentials() {
        let mut b = Browser::default();
        let counts = b.apply_import(&setup());
        assert_eq!(
            counts,
            ImportedCounts {
                folders: 2,
                pinned: 3,
                essentials: 2,
            }
        );
        let space = b.active_space();
        assert_eq!(space.pinned().len(), 3);
        let names: Vec<&str> = space.folders().iter().map(|f| f.name()).collect();
        assert_eq!(names, ["Favorites", "Reading"]);
        assert_eq!(space.folders()[1].tabs().len(), 1);
        assert_eq!(b.essentials().len(), 2);
        assert_eq!(
            b.tab(b.essentials()[0]).map(|t| t.url.as_str()),
            Some("https://github.com/")
        );
    }

    #[test]
    fn importing_twice_adds_nothing() {
        let mut b = Browser::default();
        assert!(!b.apply_import(&setup()).is_empty());
        assert!(b.apply_import(&setup()).is_empty());
        assert_eq!(b.active_space().pinned().len(), 3);
        assert_eq!(b.essentials().len(), 2);
    }

    #[test]
    fn a_page_already_open_but_unpinned_can_still_come_in() {
        let mut b = Browser::default();
        b.open_tab("https://github.com/", "GitHub");
        let counts = b.apply_import(&ImportSetup {
            folders: Vec::new(),
            essentials: vec![page("https://github.com/", "GitHub")],
        });
        assert_eq!(counts.essentials, 1);
        assert_eq!(b.essentials().len(), 1);
    }

    #[test]
    fn the_grid_holds_one_full_shape() {
        let mut b = Browser::default();
        let essentials: Vec<SetupPage> = (0..20)
            .map(|i| page(&format!("https://e{i}.test/"), "E"))
            .collect();
        let counts = b.apply_import(&ImportSetup {
            folders: Vec::new(),
            essentials,
        });
        assert_eq!(counts.essentials, crate::model::MAX_ESSENTIALS, "4 by 4");
    }
}
