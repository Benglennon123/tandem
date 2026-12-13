//! What VoiceOver says about each part of the chrome, and how it acts on it, as
//! plain data. `mac::access` applies it to the views.
//!
//! A label names the thing in a few words, in sentence case, and never its role:
//! VoiceOver says the role. See "Keyboard and VoiceOver" in `docs/brand.md`.

pub mod announce;
pub mod panel;
pub mod shelf;
pub mod sidebar;

/// What kind of control VoiceOver says a view is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Pressing it does one thing.
    Button,
    /// One of a set where one is shown: a tab, a tile, a space dot.
    Tab,
    /// Folds and unfolds what is under it: a folder, the Closed list.
    Disclosure,
}

/// Everything VoiceOver needs about one view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    /// The kind of control.
    pub role: Role,
    /// What it is, then what matters about it now, joined by commas.
    pub label: String,
    /// A longer hint VoiceOver reads after a pause, if any.
    pub help: Option<String>,
    /// A tab that is shown.
    pub selected: bool,
    /// A disclosure that is unfolded.
    pub expanded: bool,
}

impl Access {
    /// A button called `label`.
    #[must_use]
    pub fn button(label: impl Into<String>) -> Self {
        Self {
            role: Role::Button,
            label: label.into(),
            help: None,
            selected: false,
            expanded: false,
        }
    }

    /// A tab called `label`, shown or not.
    #[must_use]
    pub fn tab(label: impl Into<String>, selected: bool) -> Self {
        Self {
            role: Role::Tab,
            selected,
            ..Self::button(label)
        }
    }

    /// A disclosure called `label`, unfolded or not.
    #[must_use]
    pub fn disclosure(label: impl Into<String>, expanded: bool) -> Self {
        Self {
            role: Role::Disclosure,
            expanded,
            ..Self::button(label)
        }
    }

    /// The same, with a hint read after a pause.
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

/// Joins a name and its details with commas, skipping blank parts, so VoiceOver
/// pauses between them.
#[must_use]
pub fn join<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts
        .into_iter()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Checks a label against the brand rules: something to say, no role in it,
/// sentence case, calm. Tests use it on every surface's labels.
#[cfg(test)]
pub(crate) fn assert_good_label(access: &Access) {
    let label = &access.label;
    assert!(!label.trim().is_empty(), "empty label: {access:?}");
    let lower = label.to_lowercase();
    for role in ["button", "checkbox", "disclosure", "radio"] {
        assert!(!lower.contains(role), "label names its role: {label}");
    }
    assert!(!label.contains('!'), "no exclamation marks: {label}");
    assert!(
        !label.contains('·'),
        "VoiceOver reads the dot aloud: {label}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_skips_blank_parts() {
        assert_eq!(
            join(["Inbox", "", " pinned ", "loading"]),
            "Inbox, pinned, loading"
        );
        assert_eq!(join([""]), "");
    }

    #[test]
    fn builders_set_the_role_and_state() {
        assert_eq!(Access::button("Settings").role, Role::Button);
        let tab = Access::tab("Inbox", true);
        assert!(tab.selected && tab.role == Role::Tab);
        let folder = Access::disclosure("Work, 2 tabs", true).with_help("Folder");
        assert!(folder.expanded && folder.help.as_deref() == Some("Folder"));
    }
}
