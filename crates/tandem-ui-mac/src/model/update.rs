//! A new version that has downloaded and waits to install, as plain data: which
//! version, and what the chrome says about it. The updater sets it once Sparkle has
//! staged the update.

use std::sync::Mutex;

static READY: Mutex<Option<String>> = Mutex::new(None);

/// The menu item that restarts tandem into the new version.
pub const RESTART_MENU: &str = "Restart to update";
/// The settings button that does the same, and the confirm alert's restart button.
pub const RESTART_BUTTON: &str = "Restart now";
/// The confirm alert's button that keeps tandem open.
pub const LATER_BUTTON: &str = "Later";

/// Records that `version` has downloaded and installs when tandem quits.
pub fn set_ready(version: &str) {
    if let Ok(mut ready) = READY.lock() {
        *ready = Some(version.to_owned());
    }
}

/// The version waiting to install, if one is.
#[must_use]
pub fn ready() -> Option<String> {
    READY.lock().ok().and_then(|r| r.clone())
}

/// The shelf button's tooltip.
#[must_use]
pub fn tooltip(version: &str) -> String {
    format!("tandem {version} is ready. Restart to update.")
}

/// The toast each window shows once, when the update is ready.
#[must_use]
pub fn notice(version: &str) -> String {
    format!("tandem {version} is ready to install")
}

/// The confirm alert's title, before tandem restarts into `version`.
#[must_use]
pub fn confirm_title(version: &str) -> String {
    format!("Restart to update to tandem {version}?")
}

/// The confirm alert's text: what a restart does to what is open.
pub const CONFIRM_TEXT: &str = "tandem closes and opens again on the new version. \
    Your windows and tabs come back. Agent tabs close, so any agent at work stops.";

/// The version line in Settings, Updates: the version you have, and the one
/// ready to install, if any.
#[must_use]
pub fn settings_line(have: &str, ready: Option<&str>) -> String {
    match ready {
        Some(ready) => format!("You have tandem {have}. Version {ready} is ready to install."),
        None => format!("You have tandem {have}."),
    }
}

/// The button under it: restart into a ready update, or check for one.
#[must_use]
pub fn settings_button(ready: bool) -> &'static str {
    if ready { RESTART_BUTTON } else { "Check now" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_calm_and_lowercase() {
        for line in [
            tooltip("0.2.0"),
            notice("0.2.0"),
            settings_line("0.1.0", Some("0.2.0")),
            RESTART_MENU.to_owned(),
            RESTART_BUTTON.to_owned(),
            LATER_BUTTON.to_owned(),
            confirm_title("0.2.0"),
            CONFIRM_TEXT.to_owned(),
        ] {
            assert!(!line.contains('!'), "{line}");
            assert!(!line.contains("Tandem"), "{line}");
        }
        assert_eq!(
            tooltip("0.2.0"),
            "tandem 0.2.0 is ready. Restart to update."
        );
    }

    #[test]
    fn settings_say_what_is_ready() {
        assert_eq!(settings_line("0.2.0", None), "You have tandem 0.2.0.");
        assert_eq!(
            settings_line("0.1.0", Some("0.2.0")),
            "You have tandem 0.1.0. Version 0.2.0 is ready to install."
        );
        assert_eq!(settings_button(false), "Check now");
        assert_eq!(settings_button(true), "Restart now");
    }
}
