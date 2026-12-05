//! The human's changes to the default shortcuts, and the keymap in use.
//!
//! A [`Keymap`] holds only changes. Every action it does not mention keeps the
//! key from [`super::actions`]. The menu bar, [`super::lookup`] and every
//! shortcut label read [`active`], so they always agree with Settings.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use tandem_settings::ShortcutSettings;

use super::clash::blocked;
use super::{Action, Command, KeyBinding, Modifiers, Shortcut, actions, default_alternates};

thread_local! {
    /// The keymap the menu bar and labels use. The chrome lives on the main
    /// thread, so that is the thread that sets and reads it.
    static ACTIVE: RefCell<Keymap> = RefCell::new(Keymap::default());
}

/// A copy of the keymap in use.
#[must_use]
pub fn active() -> Keymap {
    ACTIVE.with(|k| k.borrow().clone())
}

/// Makes `keymap` the one in use. Rebuild the menu bar after, so its keys follow.
pub fn set_active(keymap: Keymap) {
    ACTIVE.with(|k| *k.borrow_mut() = keymap);
}

/// The defaults with the human's changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keymap {
    /// Actions whose key differs from the default. `None` takes the key away.
    changed: HashMap<Command, Option<KeyBinding>>,
}

impl Keymap {
    /// Reads the settings file's section. Skips, and logs, ids and keys this
    /// build does not know, and changes that would collide with another key, as
    /// a hand-edited file might hold.
    #[must_use]
    pub fn from_settings(settings: &ShortcutSettings) -> Self {
        let all = actions();
        let mut keymap = Self::default();
        for (id, spec) in &settings.overrides {
            let Some(action) = all.iter().find(|a| a.command.id() == *id) else {
                tracing::warn!(%id, "unknown action in shortcut settings");
                continue;
            };
            let binding = match spec.as_deref().map(KeyBinding::from_spec) {
                None => None,
                Some(Some(binding)) => Some(binding),
                Some(None) => {
                    tracing::warn!(%id, "unreadable key in shortcut settings");
                    continue;
                }
            };
            if let Some(found) = binding.as_ref().and_then(blocked) {
                tracing::warn!(%id, ?found, "shortcut setting not allowed, kept the default");
                continue;
            }
            keymap.set(action.command, binding);
        }
        // Two actions on one key: the changed one goes back to its default, until
        // no two share a key. Each round forgets a change, so this ends.
        while let Some(loser) = keymap.first_collision() {
            tracing::warn!(id = %loser.id(), "shortcut setting collides, kept the default");
            // Two defaults on one key leave nothing to forget. Stop rather than spin.
            if keymap.changed.remove(&loser).is_none() {
                tracing::error!(id = %loser.id(), "two default shortcuts share a key");
                break;
            }
        }
        keymap
    }

    /// A changed action whose key another action also has, if any.
    fn first_collision(&self) -> Option<Command> {
        let mut seen: HashMap<KeyBinding, Command> = HashMap::new();
        for s in self.shortcuts() {
            if let Some(first) = seen.insert(s.binding(), s.command) {
                return Some(if self.is_changed(s.command) {
                    s.command
                } else {
                    first
                });
            }
        }
        None
    }

    /// The settings file's section for this keymap.
    #[must_use]
    pub fn to_settings(&self) -> ShortcutSettings {
        let overrides: BTreeMap<String, Option<String>> = self
            .changed
            .iter()
            .map(|(command, binding)| (command.id(), binding.as_ref().map(KeyBinding::to_spec)))
            .collect();
        ShortcutSettings { overrides }
    }

    /// The key `command` has now, if any.
    #[must_use]
    pub fn binding(&self, command: Command) -> Option<KeyBinding> {
        match self.changed.get(&command) {
            Some(changed) => changed.clone(),
            None => default_binding(command),
        }
    }

    /// True when `command` has a key other than its default, or none in place of one.
    #[must_use]
    pub fn is_changed(&self, command: Command) -> bool {
        self.changed.contains_key(&command)
    }

    /// True when any action differs from the defaults.
    #[must_use]
    pub fn has_changes(&self) -> bool {
        !self.changed.is_empty()
    }

    /// Sets the key for `command`, or takes it away with `None`. Setting the
    /// default forgets the change. Leaves other actions alone: check with
    /// [`clash`] first, or use [`Keymap::assign`].
    pub fn set(&mut self, command: Command, binding: Option<KeyBinding>) {
        if binding == default_binding(command) {
            self.changed.remove(&command);
        } else {
            self.changed.insert(command, binding);
        }
    }

    /// Gives `binding` to `command` and takes it from any other action that has
    /// it. Returns the actions that lost their key.
    pub fn assign(&mut self, command: Command, binding: KeyBinding) -> Vec<Command> {
        let losers: Vec<Command> = actions()
            .iter()
            .map(|a| a.command)
            .filter(|c| *c != command && self.binding(*c).as_ref() == Some(&binding))
            .collect();
        for loser in &losers {
            self.set(*loser, None);
        }
        self.set(command, Some(binding));
        losers
    }

    /// Puts `command` back to its default key, taking that key from any other
    /// action that has it now. Returns the actions that lost their key.
    pub fn reset(&mut self, command: Command) -> Vec<Command> {
        match default_binding(command) {
            Some(binding) => self.assign(command, binding),
            None => {
                self.changed.remove(&command);
                Vec::new()
            }
        }
    }

    /// Puts every action back to its default key.
    pub fn reset_all(&mut self) {
        self.changed.clear();
    }

    /// Every action that has a key now, in menu order.
    #[must_use]
    pub fn shortcuts(&self) -> Vec<Shortcut> {
        actions()
            .into_iter()
            .filter_map(|a| {
                let binding = self.binding(a.command)?;
                Some(as_shortcut(a, binding))
            })
            .collect()
    }

    /// The menu bar's chrome items: every action that has a key now or ships
    /// with one, in menu order. An action whose key was taken away keeps its
    /// item, with no key, so it stays in reach.
    #[must_use]
    pub fn menu_shortcuts(&self) -> Vec<Shortcut> {
        actions()
            .into_iter()
            .filter_map(|a| {
                let binding = self.binding(a.command);
                if binding.is_none() && a.default.is_none() {
                    return None;
                }
                let binding = binding.unwrap_or_else(|| KeyBinding::new("", Modifiers::NONE));
                Some(as_shortcut(a, binding))
            })
            .collect()
    }

    /// The default alternates still in use: those of actions the human left
    /// alone, whose key no action has taken.
    #[must_use]
    pub fn alternates(&self) -> Vec<Shortcut> {
        let taken: Vec<KeyBinding> = self.shortcuts().iter().map(Shortcut::binding).collect();
        default_alternates()
            .into_iter()
            .filter(|alt| !self.is_changed(alt.command) && !taken.contains(&alt.binding()))
            .collect()
    }
}

/// The key `command` ships with.
#[must_use]
pub(super) fn default_binding(command: Command) -> Option<KeyBinding> {
    actions()
        .into_iter()
        .find(|a| a.command == command)
        .and_then(|a| a.default)
}

fn as_shortcut(action: Action, binding: KeyBinding) -> Shortcut {
    Shortcut {
        command: action.command,
        key: binding.key,
        modifiers: binding.modifiers,
        title: action.title,
        group: action.group,
    }
}

#[cfg(test)]
mod tests {
    use super::super::default_shortcuts;
    use super::*;

    fn cmd(key: &str) -> KeyBinding {
        KeyBinding::new(key, Modifiers::CMD)
    }

    /// Two defaults on one key would leave the keymap nothing to fall back to.
    #[test]
    fn no_two_defaults_share_a_key() {
        assert_eq!(Keymap::default().first_collision(), None);
    }

    #[test]
    fn an_empty_keymap_is_the_defaults() {
        let k = Keymap::default();
        assert_eq!(k.shortcuts(), default_shortcuts());
        assert_eq!(k.alternates(), default_alternates());
        assert!(!k.has_changes());
        assert_eq!(k.to_settings(), ShortcutSettings::default());
    }

    #[test]
    fn a_moved_key_shows_and_saves() {
        let mut k = Keymap::default();
        let lost = k.assign(Command::TogglePin, cmd("e"));
        assert!(lost.is_empty());
        assert_eq!(k.binding(Command::TogglePin), Some(cmd("e")));
        assert!(k.is_changed(Command::TogglePin));
        let saved = k.to_settings();
        assert_eq!(
            saved.overrides.get("toggle_pin"),
            Some(&Some("cmd+e".to_owned()))
        );
        assert_eq!(Keymap::from_settings(&saved), k);
    }

    #[test]
    fn assigning_a_used_key_takes_it_from_the_other_action() {
        let mut k = Keymap::default();
        let lost = k.assign(Command::DuplicateTab, cmd("d"));
        assert_eq!(lost, [Command::TogglePin]);
        assert_eq!(k.binding(Command::TogglePin), None);
        assert!(
            k.shortcuts()
                .iter()
                .all(|s| s.command != Command::TogglePin)
        );
        // Its menu item stays, with no key.
        let pin = k
            .menu_shortcuts()
            .into_iter()
            .find(|s| s.command == Command::TogglePin);
        assert_eq!(pin.map(|s| s.key), Some(String::new()));
        let saved = k.to_settings();
        assert_eq!(saved.overrides.get("toggle_pin"), Some(&None));
        assert_eq!(Keymap::from_settings(&saved), k);
    }

    #[test]
    fn setting_the_default_forgets_the_change() {
        let mut k = Keymap::default();
        k.assign(Command::NewTab, cmd("e"));
        k.assign(Command::NewTab, cmd("t"));
        assert!(!k.has_changes());
    }

    #[test]
    fn reset_takes_the_default_back() {
        let mut k = Keymap::default();
        k.assign(Command::DuplicateTab, cmd("d"));
        let lost = k.reset(Command::TogglePin);
        assert_eq!(lost, [Command::DuplicateTab]);
        assert_eq!(k.binding(Command::TogglePin), Some(cmd("d")));
        assert_eq!(k.binding(Command::DuplicateTab), None);
        k.reset(Command::DuplicateTab);
        assert!(!k.has_changes());
    }

    #[test]
    fn reset_all_goes_back_to_the_defaults() {
        let mut k = Keymap::default();
        k.assign(Command::NewTab, cmd("e"));
        k.set(Command::Reload, None);
        k.reset_all();
        assert_eq!(k, Keymap::default());
    }

    #[test]
    fn an_action_shipped_without_a_key_can_have_one() {
        let mut k = Keymap::default();
        k.assign(
            Command::RenameSpace,
            KeyBinding::new("r", Modifiers::CTRL_SHIFT),
        );
        let rename = k
            .menu_shortcuts()
            .into_iter()
            .find(|s| s.command == Command::RenameSpace);
        assert_eq!(rename.map(|s| s.key), Some("r".to_owned()));
        assert!(
            Keymap::default()
                .menu_shortcuts()
                .iter()
                .all(|s| s.command != Command::RenameSpace)
        );
    }

    #[test]
    fn alternates_give_way() {
        let mut k = Keymap::default();
        // ⌘S is the sidebar's hidden alternate. Giving it to another action drops it.
        k.assign(Command::SavePdf, cmd("s"));
        assert!(k.alternates().iter().all(|a| a.binding() != cmd("s")));
        // Moving the sidebar's key drops its other alternate too.
        let mut k = Keymap::default();
        k.assign(Command::ToggleCompact, cmd("e"));
        assert!(
            k.alternates()
                .iter()
                .all(|a| a.command != Command::ToggleCompact)
        );
        assert!(k.alternates().iter().any(|a| a.command == Command::ZoomIn));
    }

    #[test]
    fn a_bad_file_keeps_the_defaults() {
        let mut s = ShortcutSettings::default();
        for (id, spec) in [
            ("no_such_action", Some("cmd+e")),
            ("toggle_pin", Some("cmd+")),
            // Taken by New Tab.
            ("duplicate_tab", Some("cmd+t")),
            // macOS takes it.
            ("reload", Some("cmd+space")),
        ] {
            s.overrides.insert(id.to_owned(), spec.map(str::to_owned));
        }
        assert_eq!(Keymap::from_settings(&s), Keymap::default());
    }

    #[test]
    fn swapped_keys_load() {
        let mut k = Keymap::default();
        k.assign(
            Command::TogglePin,
            KeyBinding::new("d", Modifiers::CMD_SHIFT),
        );
        k.assign(Command::DuplicateTab, cmd("d"));
        assert_eq!(
            k.binding(Command::TogglePin),
            Some(KeyBinding::new("d", Modifiers::CMD_SHIFT))
        );
        assert_eq!(Keymap::from_settings(&k.to_settings()), k);
    }

    #[test]
    fn the_active_keymap_feeds_the_live_tables() {
        let mut k = Keymap::default();
        k.assign(Command::TogglePin, cmd("e"));
        set_active(k);
        assert_eq!(
            super::super::lookup("e", Modifiers::CMD),
            Some(Command::TogglePin)
        );
        assert_eq!(super::super::lookup("d", Modifiers::CMD), None);
        set_active(Keymap::default());
        assert_eq!(
            super::super::lookup("d", Modifiers::CMD),
            Some(Command::TogglePin)
        );
    }
}
