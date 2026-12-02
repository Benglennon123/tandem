//! What a new key would collide with: another tandem action, one of the
//! standard menu items tandem keeps, or a shortcut macOS takes first.

use super::{
    BarEntry, BarMenu, Command, DOWN_KEY, ESCAPE_KEY, KeyBinding, Keymap, LEFT_KEY, MenuAction,
    Modifiers, RIGHT_KEY, SPACE_KEY, SystemAction, TAB_KEY, UP_KEY, menu_bar,
};

/// Why a key cannot simply go to an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clash {
    /// Another tandem action has it. Giving it here takes it from that one.
    Action(Command),
    /// A standard menu item tandem keeps, such as Copy or Quit, has it.
    Menu(SystemAction),
    /// macOS takes it before any app sees it, or most Macs use it for this.
    System(&'static str),
    /// A key with no Command or Control would type into the page.
    NeedsModifier,
}

/// Shorthand for a set of modifiers in the table below.
const fn mods(command: bool, shift: bool, control: bool, option: bool) -> Modifiers {
    Modifiers {
        command,
        shift,
        control,
        option,
    }
}

/// Common macOS shortcuts, with what they do. macOS takes most before an app
/// sees them, and the rest mean the same thing in every Mac app.
pub const MACOS_SHORTCUTS: &[(&str, Modifiers, &str)] = &[
    (TAB_KEY, Modifiers::CMD, "switching apps"),
    (TAB_KEY, Modifiers::CMD_SHIFT, "switching apps"),
    ("`", Modifiers::CMD, "switching windows"),
    ("`", Modifiers::CMD_SHIFT, "switching windows"),
    (SPACE_KEY, Modifiers::CMD, "Spotlight"),
    (SPACE_KEY, Modifiers::CMD_OPTION, "Finder search"),
    (SPACE_KEY, Modifiers::CTRL, "input sources"),
    (SPACE_KEY, Modifiers::CMD_CTRL, "emoji and symbols"),
    ("q", Modifiers::CMD_CTRL, "locking the screen"),
    ("q", Modifiers::CMD_SHIFT, "logging out"),
    (ESCAPE_KEY, Modifiers::CMD_OPTION, "Force Quit"),
    ("3", Modifiers::CMD_SHIFT, "screenshots"),
    ("4", Modifiers::CMD_SHIFT, "screenshots"),
    ("5", Modifiers::CMD_SHIFT, "screenshots"),
    ("6", Modifiers::CMD_SHIFT, "screenshots"),
    ("3", mods(true, true, true, false), "screenshots"),
    ("4", mods(true, true, true, false), "screenshots"),
    ("h", Modifiers::CMD_OPTION, "hiding other apps"),
    ("d", Modifiers::CMD_OPTION, "showing the Dock"),
    ("m", Modifiers::CMD_OPTION, "minimizing every window"),
    ("/", Modifiers::CMD_SHIFT, "searching the Help menu"),
    (UP_KEY, Modifiers::CTRL, "Mission Control"),
    (DOWN_KEY, Modifiers::CTRL, "app windows"),
    (LEFT_KEY, Modifiers::CTRL, "moving between desktops"),
    (RIGHT_KEY, Modifiers::CTRL, "moving between desktops"),
];

/// What `binding` would collide with if `command` took it in `keymap`. `None`
/// when it is free, or `command` has it already.
#[must_use]
pub fn clash(keymap: &Keymap, command: Command, binding: &KeyBinding) -> Option<Clash> {
    if keymap.binding(command).as_ref() == Some(binding) {
        return None;
    }
    if let Some(found) = blocked(binding) {
        return Some(found);
    }
    let other = keymap
        .shortcuts()
        .into_iter()
        .chain(keymap.alternates())
        .find(|s| s.command != command && s.binding() == *binding);
    if let Some(other) = other {
        return Some(Clash::Action(other.command));
    }
    None
}

/// Why no action may have `binding` at all, whatever the keymap: it lacks
/// Command and Control, macOS uses it, or a standard menu item keeps it.
#[must_use]
pub(super) fn blocked(binding: &KeyBinding) -> Option<Clash> {
    let m = binding.modifiers;
    if !m.command && !m.control {
        return Some(Clash::NeedsModifier);
    }
    if let Some((_, _, what)) = MACOS_SHORTCUTS
        .iter()
        .find(|(key, modifiers, _)| binding.matches(key, *modifiers))
    {
        return Some(Clash::System(what));
    }
    system_items()
        .into_iter()
        .find(|(_, b)| b == binding)
        .map(|(action, _)| Clash::Menu(action))
}

/// The standard items in the menu bar that have a key, such as Copy.
fn system_items() -> Vec<(SystemAction, KeyBinding)> {
    fn walk(menu: &BarMenu, out: &mut Vec<(SystemAction, KeyBinding)>) {
        for entry in &menu.entries {
            match entry {
                BarEntry::Item(item) => {
                    if let MenuAction::System(action) = item.action
                        && !item.key.is_empty()
                    {
                        out.push((action, KeyBinding::new(&item.key, item.modifiers)));
                    }
                }
                BarEntry::Submenu(sub) => walk(sub, out),
                BarEntry::Separator => {}
            }
        }
    }
    let mut out = Vec::new();
    for menu in menu_bar() {
        walk(&menu, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{actions, default_alternates, default_shortcuts};
    use super::*;

    fn cmd(key: &str) -> KeyBinding {
        KeyBinding::new(key, Modifiers::CMD)
    }

    #[test]
    fn a_free_key_is_free() {
        let k = Keymap::default();
        assert_eq!(clash(&k, Command::TogglePin, &cmd("e")), None);
        assert_eq!(
            clash(
                &k,
                Command::RenameSpace,
                &KeyBinding::new("r", Modifiers::CTRL_SHIFT)
            ),
            None
        );
    }

    #[test]
    fn an_action_keeping_its_own_key_is_no_clash() {
        let k = Keymap::default();
        assert_eq!(clash(&k, Command::TogglePin, &cmd("d")), None);
        assert_eq!(
            clash(
                &k,
                Command::CloseFind,
                &KeyBinding::new(ESCAPE_KEY, Modifiers::NONE)
            ),
            None
        );
    }

    #[test]
    fn another_actions_key_names_it() {
        let k = Keymap::default();
        assert_eq!(
            clash(&k, Command::DuplicateTab, &cmd("d")),
            Some(Clash::Action(Command::TogglePin))
        );
        // Hidden alternates count too: ⌘S toggles the sidebar.
        assert_eq!(
            clash(&k, Command::SavePdf, &cmd("s")),
            Some(Clash::Action(Command::ToggleCompact))
        );
    }

    #[test]
    fn standard_menu_keys_are_kept() {
        let k = Keymap::default();
        assert_eq!(
            clash(&k, Command::TogglePin, &cmd("c")),
            Some(Clash::Menu(SystemAction::Copy))
        );
        assert_eq!(
            clash(&k, Command::TogglePin, &cmd("q")),
            Some(Clash::Menu(SystemAction::Quit))
        );
        assert_eq!(
            clash(&k, Command::TogglePin, &cmd(",")),
            Some(Clash::Menu(SystemAction::Settings))
        );
    }

    #[test]
    fn macos_keys_are_refused() {
        let k = Keymap::default();
        assert_eq!(
            clash(&k, Command::TogglePin, &cmd(SPACE_KEY)),
            Some(Clash::System("Spotlight"))
        );
        assert_eq!(
            clash(
                &k,
                Command::TogglePin,
                &KeyBinding::new("4", Modifiers::CMD_SHIFT)
            ),
            Some(Clash::System("screenshots"))
        );
        assert_eq!(
            clash(
                &k,
                Command::NextSpace,
                &KeyBinding::new(RIGHT_KEY, Modifiers::CTRL)
            ),
            Some(Clash::System("moving between desktops"))
        );
    }

    #[test]
    fn a_bare_key_needs_a_modifier() {
        let k = Keymap::default();
        for m in [
            Modifiers::NONE,
            mods(false, true, false, false),
            mods(false, false, false, true),
        ] {
            assert_eq!(
                clash(&k, Command::TogglePin, &KeyBinding::new("e", m)),
                Some(Clash::NeedsModifier)
            );
        }
    }

    /// The keys tandem ships never collide with each other, the standard menu
    /// items or macOS, so the defaults stay as they were.
    #[test]
    fn no_default_collides() {
        let k = Keymap::default();
        for a in actions() {
            if let Some(b) = &a.default {
                assert_eq!(clash(&k, a.command, b), None, "{:?}", a.command);
                let system = MACOS_SHORTCUTS.iter().any(|(key, m, _)| b.matches(key, *m));
                assert!(!system, "{:?}", a.command);
            }
        }
        for alt in default_alternates() {
            assert!(
                default_shortcuts()
                    .iter()
                    .all(|s| s.binding() != alt.binding()),
                "{:?}",
                alt.command
            );
        }
    }
}
