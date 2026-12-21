//! What link rules look like in the chrome: the spaces a rule can name, and the menu
//! a quick window makes a rule from.
//!
//! The rules and how they match are [`tandem_settings::LinkRules`].

use tandem_core::SpaceKey;
use tandem_settings::LinkSite;

/// What a rule says when its space is not in any open window.
pub const SPACE_GONE: &str = "Its space is gone. Choose another.";

/// A space a rule can open links in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSpace {
    /// Names the space in the rule.
    pub key: SpaceKey,
    /// Its name, as a menu lists it.
    pub name: String,
}

/// Every space of `windows`, one list per window with the window in use first. A
/// name an earlier window has already says it is in another window.
#[must_use]
pub fn every_space(windows: Vec<Vec<LinkSpace>>) -> Vec<LinkSpace> {
    let mut all: Vec<LinkSpace> = Vec::new();
    for window in windows {
        let earlier = all.len();
        for mut space in window {
            if all[..earlier].iter().any(|s| s.name == space.name) {
                space.name = format!("{} (another window)", space.name);
            }
            all.push(space);
        }
    }
    all
}

/// The line under a rule's site: where its links open.
#[must_use]
pub fn opens_in(space: SpaceKey, spaces: &[LinkSpace]) -> String {
    spaces
        .iter()
        .find(|s| s.key == space)
        .map_or_else(|| SPACE_GONE.to_owned(), |s| format!("Opens in {}", s.name))
}

/// One line of the menu a quick window makes a rule from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleLine {
    /// Says what picking a space under it does.
    Heading(String),
    /// Makes the rule.
    Pick {
        /// The links the rule covers.
        site: LinkSite,
        /// The space they open in from then on.
        space: LinkSpace,
    },
    /// A line between groups.
    Separator,
}

/// The menu for a quick window opened with `url`: every space under each site worth
/// a rule. Empty when the link has no site.
#[must_use]
pub fn rule_menu(url: &str, spaces: &[LinkSpace]) -> Vec<RuleLine> {
    let mut lines = Vec::new();
    for site in LinkSite::offers(url) {
        if !lines.is_empty() {
            lines.push(RuleLine::Separator);
        }
        lines.push(RuleLine::Heading(format!("Always open {site} in")));
        lines.extend(spaces.iter().map(|space| RuleLine::Pick {
            site: site.clone(),
            space: space.clone(),
        }));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(name: &str) -> LinkSpace {
        LinkSpace {
            key: SpaceKey::new(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn a_name_another_window_repeats_says_so() {
        let all = every_space(vec![
            vec![space("Personal"), space("Work")],
            vec![space("Work"), space("Travel")],
        ]);
        let names: Vec<_> = all.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["Personal", "Work", "Work (another window)", "Travel"]
        );
        assert_ne!(all[1].key, all[2].key);
    }

    #[test]
    fn a_rule_names_its_space_or_says_it_is_gone() {
        let work = space("Work");
        assert_eq!(
            opens_in(work.key, &[space("Home"), work.clone()]),
            "Opens in Work"
        );
        assert_eq!(opens_in(SpaceKey::new(), &[work]), SPACE_GONE);
    }

    #[test]
    fn the_menu_lists_every_space_under_each_site() {
        let spaces = [space("Home"), space("Work")];
        let lines = rule_menu("https://github.com/work/app", &spaces);
        assert_eq!(lines.len(), 7);
        assert_eq!(
            lines[0],
            RuleLine::Heading("Always open github.com in".into())
        );
        assert_eq!(lines[3], RuleLine::Separator);
        assert_eq!(
            lines[4],
            RuleLine::Heading("Always open github.com/work in".into())
        );
        let RuleLine::Pick { site, space } = &lines[6] else {
            panic!("a space to pick");
        };
        assert_eq!(site.to_string(), "github.com/work");
        assert_eq!(*space, spaces[1]);
        assert!(rule_menu("file:///tmp/a.html", &spaces).is_empty());
    }
}
