//! Recording a new shortcut in Settings: which action listens for keys, what a
//! key press does, and the line shown under the action while it happens.

use super::{Clash, Command, DELETE_KEY, ESCAPE_KEY, KeyBinding, Keymap, SystemAction, clash};

/// Where a recording stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    /// Nothing is recording.
    Idle,
    /// Waiting for keys for an action. `refused` is the last press it turned down.
    Listening {
        command: Command,
        refused: Option<(KeyBinding, Clash)>,
    },
    /// The keys belong to another action. Asks before taking them.
    Asking {
        command: Command,
        binding: KeyBinding,
        other: Command,
    },
}

/// What the line under an action says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    /// How to record. Nothing went wrong.
    Hint,
    /// The keys belong to another action. Offers Replace and Cancel.
    Ask,
    /// The keys cannot be used. Listening goes on.
    Refused,
}

/// The line shown under the action being recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorNote {
    /// The action it sits under.
    pub command: Command,
    /// What it says.
    pub text: String,
    /// What kind of line it is.
    pub kind: NoteKind,
}

/// The keymap being edited, and the recording in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutEditor {
    keymap: Keymap,
    stage: Stage,
}

impl ShortcutEditor {
    /// Edits `keymap`, with nothing recording.
    #[must_use]
    pub fn new(keymap: Keymap) -> Self {
        Self {
            keymap,
            stage: Stage::Idle,
        }
    }

    /// The keymap as edited so far.
    #[must_use]
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// The action listening for keys, or asking about them.
    #[must_use]
    pub fn recording(&self) -> Option<Command> {
        match self.stage {
            Stage::Idle => None,
            Stage::Listening { command, .. } | Stage::Asking { command, .. } => Some(command),
        }
    }

    /// True while key presses should come here rather than go to the menu.
    #[must_use]
    pub fn is_listening(&self) -> bool {
        matches!(self.stage, Stage::Listening { .. })
    }

    /// Starts listening for keys for `command`. Stops any other recording.
    pub fn listen(&mut self, command: Command) {
        self.stage = Stage::Listening {
            command,
            refused: None,
        };
    }

    /// Stops recording and changes nothing.
    pub fn cancel(&mut self) {
        self.stage = Stage::Idle;
    }

    /// A key press while listening. Escape alone cancels and Delete alone takes
    /// the shortcut away. Returns true when the keymap changed.
    pub fn press(&mut self, binding: KeyBinding) -> bool {
        let Stage::Listening { command, .. } = self.stage else {
            return false;
        };
        if binding.modifiers == super::Modifiers::NONE {
            if binding.key == ESCAPE_KEY {
                self.cancel();
                return false;
            }
            if binding.key == DELETE_KEY {
                self.cancel();
                return self.clear(command);
            }
        }
        match clash(&self.keymap, command, &binding) {
            None => {
                let before = self.keymap.clone();
                self.keymap.assign(command, binding);
                self.cancel();
                before != self.keymap
            }
            Some(Clash::Action(other)) => {
                self.stage = Stage::Asking {
                    command,
                    binding,
                    other,
                };
                false
            }
            Some(found) => {
                self.stage = Stage::Listening {
                    command,
                    refused: Some((binding, found)),
                };
                false
            }
        }
    }

    /// Takes the keys asked about from the other action. Returns true when the
    /// keymap changed.
    pub fn replace(&mut self) -> bool {
        let Stage::Asking {
            command, binding, ..
        } = self.stage.clone()
        else {
            return false;
        };
        self.keymap.assign(command, binding);
        self.cancel();
        true
    }

    /// Takes `command`'s shortcut away. Returns true when the keymap changed.
    pub fn clear(&mut self, command: Command) -> bool {
        if self.keymap.binding(command).is_none() {
            return false;
        }
        self.keymap.set(command, None);
        true
    }

    /// Puts `command` back to its default key. Returns true when the keymap changed.
    pub fn reset(&mut self, command: Command) -> bool {
        self.cancel();
        let before = self.keymap.clone();
        self.keymap.reset(command);
        before != self.keymap
    }

    /// Puts every action back to its default key. Returns true when the keymap changed.
    pub fn reset_all(&mut self) -> bool {
        self.cancel();
        let changed = self.keymap.has_changes();
        self.keymap.reset_all();
        changed
    }

    /// Takes a keymap changed elsewhere, such as by another settings page.
    /// Keeps a recording going.
    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.keymap = keymap;
    }

    /// The line to show under the action being recorded, if any. `name` gives an
    /// action's name as the settings list shows it.
    #[must_use]
    pub fn note(&self, name: impl Fn(Command) -> String) -> Option<EditorNote> {
        let (command, text, kind) = match &self.stage {
            Stage::Idle => return None,
            Stage::Listening {
                command,
                refused: None,
            } => (
                *command,
                "Type the new keys. Escape cancels, Delete removes the shortcut.".to_owned(),
                NoteKind::Hint,
            ),
            Stage::Listening {
                command,
                refused: Some((binding, found)),
            } => (*command, refusal(binding, *found), NoteKind::Refused),
            Stage::Asking {
                command,
                binding,
                other,
            } => (
                *command,
                format!(
                    "{} is used by {}. Use it here instead?",
                    binding.label(),
                    name(*other)
                ),
                NoteKind::Ask,
            ),
        };
        Some(EditorNote {
            command,
            text,
            kind,
        })
    }
}

/// Why `binding` was turned down.
fn refusal(binding: &KeyBinding, found: Clash) -> String {
    let keys = binding.label();
    match found {
        Clash::NeedsModifier => "Hold Command or Control with the key.".to_owned(),
        Clash::System(what) => format!("macOS uses {keys} for {what}. Try other keys."),
        Clash::Menu(action) => format!("{keys} is {}. Try other keys.", menu_name(action)),
        // The editor asks about these instead.
        Clash::Action(_) => format!("{keys} is in use. Try other keys."),
    }
}

/// A standard menu item's name, as a sentence says it.
fn menu_name(action: SystemAction) -> &'static str {
    match action {
        SystemAction::About => "About tandem",
        SystemAction::Settings => "Settings",
        SystemAction::CheckForUpdates => "Check for updates",
        SystemAction::RestartToUpdate => "Restart to update",
        SystemAction::Hide => "Hide tandem",
        SystemAction::Quit => "Quit tandem",
        SystemAction::Undo => "Undo",
        SystemAction::Redo => "Redo",
        SystemAction::Cut => "Cut",
        SystemAction::Copy => "Copy",
        SystemAction::Paste => "Paste",
        SystemAction::SelectAll => "Select all",
        SystemAction::Minimize => "Minimize",
        SystemAction::FullScreen => "Enter full screen",
        SystemAction::WholeScreen => "Enter whole screen",
        SystemAction::CloseWindow => "Close window",
        SystemAction::SendFeedback => "Send feedback",
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Modifiers, SPACE_KEY};
    use super::*;

    fn cmd(key: &str) -> KeyBinding {
        KeyBinding::new(key, Modifiers::CMD)
    }

    fn name(c: Command) -> String {
        format!("{c:?}")
    }

    fn editor() -> ShortcutEditor {
        ShortcutEditor::new(Keymap::default())
    }

    #[test]
    fn a_free_key_is_taken_at_once() {
        let mut e = editor();
        e.listen(Command::TogglePin);
        assert!(e.is_listening());
        assert_eq!(e.note(name).map(|n| n.kind), Some(NoteKind::Hint));
        assert!(e.press(cmd("e")));
        assert_eq!(e.recording(), None);
        assert_eq!(e.note(name), None);
        assert_eq!(e.keymap().binding(Command::TogglePin), Some(cmd("e")));
    }

    #[test]
    fn presses_do_nothing_unless_listening() {
        let mut e = editor();
        assert!(!e.press(cmd("e")));
        assert_eq!(e.keymap(), &Keymap::default());
    }

    #[test]
    fn escape_cancels_and_delete_clears() {
        let mut e = editor();
        e.listen(Command::TogglePin);
        assert!(!e.press(KeyBinding::new(ESCAPE_KEY, Modifiers::NONE)));
        assert_eq!(e.recording(), None);
        assert_eq!(e.keymap(), &Keymap::default());
        e.listen(Command::TogglePin);
        assert!(e.press(KeyBinding::new(DELETE_KEY, Modifiers::NONE)));
        assert_eq!(e.keymap().binding(Command::TogglePin), None);
        assert_eq!(e.recording(), None);
    }

    #[test]
    fn another_actions_key_asks_first() {
        let mut e = editor();
        e.listen(Command::DuplicateTab);
        assert!(!e.press(cmd("d")));
        assert!(!e.is_listening());
        assert_eq!(e.recording(), Some(Command::DuplicateTab));
        let note = e.note(name);
        assert_eq!(note.as_ref().map(|n| n.kind), Some(NoteKind::Ask));
        assert_eq!(
            note.map(|n| n.text).as_deref(),
            Some("⌘D is used by TogglePin. Use it here instead?")
        );
        assert!(e.replace());
        assert_eq!(e.keymap().binding(Command::DuplicateTab), Some(cmd("d")));
        assert_eq!(e.keymap().binding(Command::TogglePin), None);
        assert_eq!(e.recording(), None);
    }

    #[test]
    fn cancelling_the_question_changes_nothing() {
        let mut e = editor();
        e.listen(Command::DuplicateTab);
        e.press(cmd("d"));
        e.cancel();
        assert!(!e.replace());
        assert_eq!(e.keymap(), &Keymap::default());
    }

    #[test]
    fn refused_keys_say_why_and_keep_listening() {
        let mut e = editor();
        e.listen(Command::TogglePin);
        assert!(!e.press(cmd(SPACE_KEY)));
        assert!(e.is_listening());
        let note = e.note(name);
        assert_eq!(note.as_ref().map(|n| n.kind), Some(NoteKind::Refused));
        assert_eq!(
            note.map(|n| n.text).as_deref(),
            Some("macOS uses ⌘Space for Spotlight. Try other keys.")
        );
        e.press(cmd("c"));
        assert_eq!(
            e.note(name).map(|n| n.text).as_deref(),
            Some("⌘C is Copy. Try other keys.")
        );
        e.press(KeyBinding::new("e", Modifiers::NONE));
        assert_eq!(
            e.note(name).map(|n| n.text).as_deref(),
            Some("Hold Command or Control with the key.")
        );
        assert!(e.press(cmd("e")));
        assert_eq!(e.keymap().binding(Command::TogglePin), Some(cmd("e")));
    }

    #[test]
    fn reset_and_reset_all() {
        let mut e = editor();
        e.listen(Command::NewTab);
        e.press(cmd("e"));
        e.listen(Command::Reload);
        e.press(KeyBinding::new(DELETE_KEY, Modifiers::NONE));
        assert!(e.reset(Command::NewTab));
        assert!(!e.reset(Command::NewTab));
        assert!(e.keymap().is_changed(Command::Reload));
        assert!(e.reset_all());
        assert!(!e.reset_all());
        assert_eq!(e.keymap(), &Keymap::default());
    }

    #[test]
    fn notes_are_calm() {
        let mut e = editor();
        e.listen(Command::TogglePin);
        for b in [cmd("d"), cmd(SPACE_KEY), cmd("q")] {
            e.listen(Command::DuplicateTab);
            e.press(b);
            let text = e.note(name).map(|n| n.text).unwrap_or_default();
            assert!(!text.contains('!'), "{text}");
            assert!(!text.is_empty());
        }
    }
}
