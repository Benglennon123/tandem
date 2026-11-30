//! The replay videos on disk, one per agent tab at most, and when each must go.
//!
//! A video is made from a tab's frames at one [`super::Replay::version`]. New frames
//! make it stale. It is deleted when its tab closes or goes back to the human, and
//! when a fresher one replaces it. See ADR 0034.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tandem_core::TabId;

/// The videos made so far, by tab.
#[derive(Debug, Default)]
pub struct Videos {
    dir: PathBuf,
    made: HashMap<TabId, (u64, PathBuf)>,
}

impl Videos {
    /// Videos kept in `dir`.
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            made: HashMap::new(),
        }
    }

    /// Where the video of `tab`'s frames at `version` goes.
    #[must_use]
    pub fn path_for(&self, tab: TabId, version: u64) -> PathBuf {
        self.dir.join(format!("{tab}-{version}.mp4"))
    }

    /// The folder videos go in.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The video of `tab` if it shows frames at `version`.
    #[must_use]
    pub fn fresh(&self, tab: TabId, version: u64) -> Option<&Path> {
        self.made
            .get(&tab)
            .filter(|(v, _)| *v == version)
            .map(|(_, path)| path.as_path())
    }

    /// Notes a video made for `tab`. Returns the one it replaces, to delete.
    pub fn insert(&mut self, tab: TabId, version: u64, path: PathBuf) -> Option<PathBuf> {
        self.made
            .insert(tab, (version, path.clone()))
            .map(|(_, old)| old)
            .filter(|old| *old != path)
    }

    /// Forgets every video whose tab `keep` turns down. Returns them, to delete.
    pub fn retain(&mut self, keep: impl Fn(TabId) -> bool) -> Vec<PathBuf> {
        let gone: Vec<TabId> = self.made.keys().copied().filter(|t| !keep(*t)).collect();
        gone.into_iter()
            .filter_map(|t| self.made.remove(&t).map(|(_, p)| p))
            .collect()
    }

    /// Forgets every video. Returns them, to delete.
    pub fn drain(&mut self) -> Vec<PathBuf> {
        self.made.drain().map(|(_, (_, p))| p).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_is_fresh_until_new_frames_and_goes_with_its_tab() {
        let mut videos = Videos::new(PathBuf::from("/tmp/r"));
        let (a, b) = (TabId::new(), TabId::new());
        let first = videos.path_for(a, 3);
        assert!(first.starts_with("/tmp/r"));
        assert_eq!(videos.insert(a, 3, first.clone()), None);
        assert_eq!(videos.fresh(a, 3), Some(first.as_path()));
        assert_eq!(videos.fresh(a, 4), None);
        let second = videos.path_for(a, 4);
        assert_eq!(videos.insert(a, 4, second.clone()), Some(first));
        videos.insert(b, 1, videos.path_for(b, 1));
        assert_eq!(videos.retain(|t| t == b), vec![second]);
        assert_eq!(videos.fresh(a, 4), None);
        assert_eq!(videos.drain().len(), 1);
    }
}
