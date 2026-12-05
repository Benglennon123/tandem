//! How much of each sidebar feature a window holds, for the daily usage summary.
//! Counts only, never a tab's page or a space's name.

use super::{Browser, Section};

/// What one window's sidebar holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageCounts {
    /// Spaces.
    pub spaces: usize,
    /// Essentials tiles.
    pub essentials: usize,
    /// Pinned tabs, every space.
    pub pinned: usize,
    /// Folders, every space.
    pub folders: usize,
}

impl std::ops::AddAssign for UsageCounts {
    fn add_assign(&mut self, other: Self) {
        self.spaces += other.spaces;
        self.essentials += other.essentials;
        self.pinned += other.pinned;
        self.folders += other.folders;
    }
}

impl Browser {
    /// What this window's sidebar holds.
    #[must_use]
    pub fn usage_counts(&self) -> UsageCounts {
        let spaces = self.spaces();
        UsageCounts {
            spaces: spaces.len(),
            essentials: self.all_essentials().count(),
            pinned: spaces
                .iter()
                .map(|s| s.section(Section::Pinned).len())
                .sum(),
            folders: spaces.iter().map(|s| s.folders().len()).sum(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_the_sidebar_holds() {
        let mut b = Browser::new("Personal");
        let a = b.open_tab("https://a.example/", "A");
        let _ = b.open_tab("https://b.example/", "B");
        assert_eq!(
            b.usage_counts(),
            UsageCounts {
                spaces: 1,
                ..UsageCounts::default()
            }
        );
        b.set_pinned(a, true).ok();
        b.add_space("Work");
        let counts = b.usage_counts();
        assert_eq!((counts.spaces, counts.pinned), (2, 1));
        let mut sum = counts;
        sum += counts;
        assert_eq!(sum.spaces, 4);
    }
}
