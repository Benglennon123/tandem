//! Putting an import into a window: Pinned folders.
//!
//! `model::import_setup` plans what to add from another browser's bookmarks. This
//! file adds it: each folder becomes a folder in the active space's Pinned section.
//!
//! A page already pinned is left out, so importing twice, or from two browsers
//! that share a favorites folder, adds nothing twice.
//!
//! Its folders start folded. Nothing it adds opens. The page showing before, or none, still shows after.

use super::{Browser, Section};
use crate::model::import_setup::ImportSetup;

/// What an import added to a window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportedCounts {
    /// Folders made in the Pinned section.
    pub folders: usize,
    /// Tabs pinned into them.
    pub pinned: usize,
}

impl ImportedCounts {
    /// True when nothing was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Browser {
    /// Adds an import's folders to the active space's Pinned section. Returns what
    /// it added.
    pub fn apply_import(&mut self, setup: &ImportSetup) -> ImportedCounts {
        let mut counts = ImportedCounts::default();
        let space = self.active_space().id();
        // Adding a tab to a space with none showing would show it.
        let shown = self.active_space().active();
        let seen = self.active_space().recent().to_vec();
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
            // Imported folders start folded, so the sidebar stays short and calm.
            if let Some(made) = self
                .new_folder(&ids, Section::Pinned, Some(&folder.name))
                .ok()
                .flatten()
            {
                self.toggle_folder(made);
                counts.folders += 1;
                counts.pinned += tabs;
            }
        }
        let space = &mut self.spaces[self.active_space];
        space.set_active(shown);
        // Nor does it count as seen.
        let unseen: Vec<_> = space
            .recent()
            .iter()
            .copied()
            .filter(|t| !seen.contains(t))
            .collect();
        for tab in unseen {
            space.forget(tab);
        }
        if !counts.is_empty() {
            tracing::info!(
                folders = counts.folders,
                pinned = counts.pinned,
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
        }
    }

    #[test]
    fn folders_become_pinned_folders() {
        let mut b = Browser::default();
        let counts = b.apply_import(&setup());
        assert_eq!(
            counts,
            ImportedCounts {
                folders: 2,
                pinned: 3,
            }
        );
        let space = b.active_space();
        assert_eq!(space.pinned().len(), 3);
        let names: Vec<&str> = space.folders().iter().map(|f| f.name()).collect();
        assert_eq!(names, ["Favorites", "Reading"]);
        assert_eq!(space.folders()[1].tabs().len(), 1);
        assert!(b.essentials().is_empty(), "the human picks Essentials");
    }

    #[test]
    fn importing_opens_nothing() {
        let mut b = Browser::new("Home");
        b.apply_import(&setup());
        assert!(b.active_tab().is_none());
        assert!(b.active_space().recent().is_empty());
    }

    #[test]
    fn imported_folders_start_folded() {
        let mut b = Browser::new("Home");
        b.apply_import(&setup());
        let space = b.active_space();
        assert!(!space.folders().is_empty());
        assert!(space.folders().iter().all(|f| f.is_collapsed()));
    }

    #[test]
    fn importing_keeps_the_page_showing() {
        let mut b = Browser::new("Home");
        let open = b.open_tab("https://example.net/", "Open");
        b.apply_import(&setup());
        assert_eq!(b.active_tab().map(|t| t.id), Some(open));
    }

    #[test]
    fn importing_twice_adds_nothing() {
        let mut b = Browser::default();
        assert!(!b.apply_import(&setup()).is_empty());
        assert!(b.apply_import(&setup()).is_empty());
        assert_eq!(b.active_space().pinned().len(), 3);
    }
}
