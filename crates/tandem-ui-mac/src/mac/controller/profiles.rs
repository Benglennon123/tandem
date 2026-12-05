//! Space profiles, for the controller: the space menu's actions, the profile
//! sheet, the profile menu in the new space sheet, and reloading pages whose
//! profile changed.
//!
//! The model is `Browser::pick_profile` and `Browser::stale_views`. A page made
//! in one profile cannot change profile, so a tab that moves to a space in
//! another profile, or whose space switches profile, drops its page. It loads
//! again, in the new profile, as it is next shown.

use block2::RcBlock;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSPopUpButton};
use tandem_core::SessionId;

use super::*;
use crate::model::tab_menu::TabAction;

/// Width of the profile menu in a sheet.
const MENU_WIDTH: f64 = 240.0;

/// Title of the profile menu's last entry, which makes a profile named after the space.
const NEW_PROFILE: &str = "New profile";

/// Pages and the profile each was made in. Lives in [`State`].
pub(super) type ViewProfiles = HashMap<TabId, Option<SessionId>>;

impl State {
    /// Does one action from the space header's menu, or the strip's space
    /// button. The caller renders.
    pub(super) fn space_action(&mut self, space: SpaceId, action: TabAction) {
        tracing::info!(?space, ?action, "space action");
        match action {
            // The name sheet needs the state free, so it runs after this event.
            TabAction::RenameSpace => self
                .deferred
                .push((Command::RenameSpace, tandem_telemetry::Via::TabMenu)),
            TabAction::NewSpace => self
                .deferred
                .push((Command::NewSpace, tandem_telemetry::Via::TabMenu)),
            // From the strip's space button: show that space.
            TabAction::MoveToSpace(index) => {
                self.browser.switch_space(index);
            }
            TabAction::UseProfile(index) => {
                let _ = self.browser.pick_profile(space, index);
            }
            _ => {}
        }
    }

    /// Notes the profile the mounted page of `tab` was made in.
    pub(super) fn note_view_profile(&mut self, tab: TabId) {
        let profile = self.browser.profile_of(tab);
        self.view_profiles.insert(tab, profile);
    }

    /// Drops every page made in a profile its tab no longer loads in. Each loads
    /// again in the right profile when it is next shown, the showing one now.
    pub(super) fn reload_stale_profiles(&mut self) {
        let views = &self.tab_views;
        self.view_profiles.retain(|tab, _| views.contains(*tab));
        let stale = self
            .browser
            .stale_views(self.view_profiles.iter().map(|(t, p)| (*t, *p)));
        for tab in stale {
            if self.ui.mounted.as_ref().is_some_and(|m| m.0 == tab)
                && let Some((_, view)) = self.ui.mounted.take()
            {
                view.removeFromSuperview();
                self.content.tab_hidden(tab);
            }
            self.tab_views.release(tab);
            self.view_profiles.remove(&tab);
            self.idle.forget(tab);
            self.content
                .tab_unloaded(tab, crate::model::UnloadReason::Profile);
            tracing::info!(%tab, "tab reloads in its new profile");
        }
    }
}

/// A pop-up menu of every profile, Default first, then "New profile". Selects
/// `current`.
pub(super) fn profile_menu(
    mtm: MainThreadMarker,
    browser: &Browser,
    current: Option<SessionId>,
) -> Retained<NSPopUpButton> {
    let menu =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    let choices = browser.profiles().choices();
    for (_, name) in &choices {
        menu.addItemWithTitle(&NSString::from_str(name));
    }
    menu.addItemWithTitle(&NSString::from_str(NEW_PROFILE));
    let selected = choices.iter().position(|(p, _)| *p == current).unwrap_or(0);
    menu.selectItemAtIndex(isize::try_from(selected).unwrap_or(0));
    let height = menu.fittingSize().height;
    menu.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(MENU_WIDTH, height),
    ));
    menu
}

/// The index of [`crate::model::Profiles::choices`] picked in a profile menu.
/// One past the end is "New profile".
pub(super) fn picked(menu: &NSPopUpButton) -> usize {
    usize::try_from(menu.indexOfSelectedItem()).unwrap_or(0)
}

impl ChromeController {
    /// Asks which profile the showing space loads in, for `Command::SpaceProfile`.
    /// Call only when the state is free.
    pub(super) fn prompt_space_profile(&self) {
        let mtm = self.mtm();
        let Some((window, space, name, menu)) = self.with_state(|s| {
            let active = s.browser.active_space();
            let menu = profile_menu(mtm, &s.browser, active.profile());
            (s.window(), active.id(), active.name().to_owned(), menu)
        }) else {
            return;
        };
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&format!("Profile for {name}")));
        alert.setInformativeText(&NSString::from_str(
            "Each profile keeps its own logins. Open tabs load again in the new profile.",
        ));
        alert.setAccessoryView(Some(&menu));
        alert.addButtonWithTitle(&NSString::from_str("Use profile"));
        alert.addButtonWithTitle(&NSString::from_str("Cancel"));
        alert.layout();

        let weak = Weak::from(self);
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if response != NSAlertFirstButtonReturn {
                return;
            }
            let index = picked(&menu);
            let Some(controller) = weak.load() else {
                return;
            };
            controller.with_state(|s| {
                let _ = s.browser.pick_profile(space, index);
                s.render(0.0);
            });
        });
        alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
    }
}
