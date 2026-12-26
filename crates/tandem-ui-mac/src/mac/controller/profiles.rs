//! Space profiles, for the controller: the space menu's actions, and reloading
//! pages whose profile changed.
//!
//! Every space is its own profile, see `Browser::new_space`. The model is
//! `Browser::stale_views`. A page made in one profile cannot change profile,
//! so a tab that moves to a space in another profile drops its page. It loads
//! again, in the new profile, as it is next shown.

use tandem_core::SessionId;

use super::*;
use crate::model::tab_menu::TabAction;

/// A page moving between windows, with the profile it was made in.
pub(crate) type MovedPage = crate::model::pages::MovedPage<Retained<NSView>>;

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
