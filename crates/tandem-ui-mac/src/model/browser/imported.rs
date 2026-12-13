//! Putting an import into a window: spaces, Essentials and Pinned folders.
//!
//! `model::import_setup` plans what to add from another browser. This file adds
//! it. Each imported space becomes a space of the same name on the Default
//! profile, so the human's sign-ins work there, or joins one already named so.
//! Its pinned tabs and folders go in its Pinned section. Tiles fill the Default
//! profile's Essentials, but only while that grid is empty: an import never mixes
//! into tiles the human picked. Otherwise they become a Pinned folder named
//! "Essentials". Other folders go in the Pinned section of the space showing.
//!
//! A page already pinned or in the Essentials is left out, so importing twice, or
//! from two browsers that share a favorites folder, adds nothing twice.
//!
//! Its folders start folded. Nothing it adds opens, and it does not switch
//! space. The page showing in each space before, or none, still shows after.

use tandem_core::TabId;

use super::{Browser, Section, SpaceId};
use crate::model::import_setup::{ImportSetup, SetupFolder, SetupPage, same_name};

/// Name of the Pinned folder for tiles that could not join a filled grid.
const TILES_FOLDER: &str = "Essentials";

/// What an import added to a window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportedCounts {
    /// Spaces made.
    pub spaces: usize,
    /// Tiles added to the Essentials.
    pub essentials: usize,
    /// Folders made in Pinned sections.
    pub folders: usize,
    /// Tabs pinned, in folders or not.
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
    /// Adds an import's spaces, Essentials and Pinned folders. Returns what it
    /// added.
    pub fn apply_import(&mut self, setup: &ImportSetup) -> ImportedCounts {
        let mut counts = ImportedCounts::default();
        // Adding a tab to a space with none showing would show it, and nor does
        // an added tab count as seen.
        let before: Vec<_> = self
            .spaces
            .iter()
            .map(|s| (s.id(), s.active(), s.recent().to_vec()))
            .collect();
        let here = self.active_space().id();
        let mut tiles_left = Vec::new();
        if self.essentials_of(None).is_empty() {
            for page in &setup.essentials {
                if self.keeps_page(&page.url) {
                    continue;
                }
                match self.add_essential_page_to(None, page.url.clone(), page.title.clone()) {
                    Some(_) => counts.essentials += 1,
                    None => tiles_left.push(page.clone()),
                }
            }
        } else {
            tiles_left.extend(setup.essentials.iter().cloned());
        }
        if !tiles_left.is_empty() {
            let folder = SetupFolder {
                name: TILES_FOLDER.to_owned(),
                pages: tiles_left,
            };
            self.pin_folder(here, &folder, &mut counts);
        }
        for space in &setup.spaces {
            let id = match self
                .spaces
                .iter()
                .find(|s| same_name(s.name(), &space.name))
            {
                Some(found) => found.id(),
                None => {
                    counts.spaces += 1;
                    let name = match space.name.trim() {
                        "" => format!("Space {}", self.spaces.len() + 1),
                        n => n.to_owned(),
                    };
                    self.add_space(name)
                }
            };
            for page in &space.pages {
                if self.pin_page(id, page).is_some() {
                    counts.pinned += 1;
                }
            }
            for folder in &space.folders {
                self.pin_folder(id, folder, &mut counts);
            }
        }
        for folder in &setup.folders {
            self.pin_folder(here, folder, &mut counts);
        }
        for (id, shown, seen) in before {
            let Some(space) = self.spaces.iter_mut().find(|s| s.id() == id) else {
                continue;
            };
            space.set_active(shown);
            let unseen: Vec<_> = space
                .recent()
                .iter()
                .copied()
                .filter(|t| !seen.contains(t))
                .collect();
            for tab in unseen {
                space.forget(tab);
            }
        }
        // A new space has nothing showing and nothing seen.
        let known = self.spaces.len() - counts.spaces;
        for space in &mut self.spaces[known..] {
            space.set_active(None);
            let all = space.recent().to_vec();
            for tab in all {
                space.forget(tab);
            }
        }
        if !counts.is_empty() {
            tracing::info!(
                spaces = counts.spaces,
                essentials = counts.essentials,
                folders = counts.folders,
                pinned = counts.pinned,
                "import added to the window"
            );
        }
        counts
    }

    /// Pins a page in a space's Pinned section, unless it is kept already.
    fn pin_page(&mut self, space: SpaceId, page: &SetupPage) -> Option<TabId> {
        if self.keeps_page(&page.url) {
            return None;
        }
        self.add_tab(
            space,
            Section::Pinned,
            page.url.clone(),
            page.title.clone(),
            false,
        )
        .ok()
    }

    /// Makes a folded Pinned folder in a space from the pages not kept already.
    fn pin_folder(&mut self, space: SpaceId, folder: &SetupFolder, counts: &mut ImportedCounts) {
        let ids: Vec<_> = folder
            .pages
            .iter()
            .filter_map(|page| self.pin_page(space, page))
            .collect();
        if ids.is_empty() {
            return;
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

    /// True when a page with this URL is already pinned or in the Essentials.
    fn keeps_page(&self, url: &str) -> bool {
        self.tabs().any(|t| {
            t.url == url
                && (self.is_essential(t.id)
                    || self
                        .position(t.id)
                        .is_some_and(|(s, _)| s == Section::Pinned))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::import_setup::SetupSpace;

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
            ..ImportSetup::default()
        }
    }

    fn arc() -> ImportSetup {
        ImportSetup {
            essentials: vec![page("https://mail.test/", "Mail")],
            spaces: vec![
                SetupSpace {
                    name: "Work".into(),
                    pages: vec![page("https://linear.app/", "Linear")],
                    folders: vec![SetupFolder {
                        name: "Rust".into(),
                        pages: vec![page("https://docs.rs/", "Docs")],
                    }],
                },
                SetupSpace {
                    name: "home".into(),
                    pages: vec![page("https://news.test/", "News")],
                    folders: Vec::new(),
                },
            ],
            folders: Vec::new(),
        }
    }

    #[test]
    fn spaces_are_made_on_the_default_profile() {
        let mut b = Browser::new("Home");
        let counts = b.apply_import(&arc());
        assert_eq!(counts.spaces, 1, "home joins Home");
        let names: Vec<&str> = b.spaces().iter().map(|s| s.name()).collect();
        assert_eq!(names, ["Home", "Work"]);
        let work = &b.spaces()[1];
        assert_eq!(work.profile(), None, "sign-ins carry over");
        assert_eq!(work.pinned().len(), 2);
        assert_eq!(work.folders()[0].name(), "Rust");
        assert!(work.folders()[0].is_collapsed());
        assert_eq!(b.spaces()[0].pinned().len(), 1);
        assert_eq!(b.active_space_index(), 0, "no switch");
    }

    #[test]
    fn tiles_fill_an_empty_grid() {
        let mut b = Browser::new("Home");
        let counts = b.apply_import(&arc());
        assert_eq!(counts.essentials, 1);
        assert_eq!(b.essentials().len(), 1);
    }

    #[test]
    fn tiles_never_mix_into_a_grid_the_human_filled() {
        let mut b = Browser::new("Home");
        assert!(b.add_essential_page("https://mine.test/", "Mine").is_some());
        let counts = b.apply_import(&arc());
        assert_eq!(counts.essentials, 0);
        assert_eq!(b.essentials().len(), 1);
        let home = &b.spaces()[0];
        let names: Vec<&str> = home.folders().iter().map(|f| f.name()).collect();
        assert_eq!(names, ["Essentials"]);
    }

    #[test]
    fn a_sidebar_import_opens_nothing_anywhere() {
        let mut b = Browser::new("Home");
        b.apply_import(&arc());
        for space in b.spaces() {
            assert!(space.active().is_none(), "{}", space.name());
            assert!(space.recent().is_empty());
        }
    }

    #[test]
    fn a_sidebar_import_twice_adds_nothing() {
        let mut b = Browser::new("Home");
        assert!(!b.apply_import(&arc()).is_empty());
        assert!(b.apply_import(&arc()).is_empty());
        assert_eq!(b.spaces().len(), 2);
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
                ..ImportedCounts::default()
            }
        );
        let space = b.active_space();
        assert_eq!(space.pinned().len(), 3);
        let names: Vec<&str> = space.folders().iter().map(|f| f.name()).collect();
        assert_eq!(names, ["Favorites", "Reading"]);
        assert_eq!(space.folders()[1].tabs().len(), 1);
        assert!(b.essentials().is_empty(), "only a sidebar brings tiles");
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
