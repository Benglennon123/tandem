//! The benchmark's scripted steps that are not commands: closing the command bar
//! and picking a URL in it. Each takes the human's path through the state. See
//! `model::scripted_session`.

use super::*;

impl State {
    /// Closes the command bar, as Escape in its field does.
    pub(crate) fn scripted_close_command_bar(&mut self) {
        self.command.close();
        self.render(0.0);
    }

    /// Opens `url` in a new tab, as typing it in the command bar and pressing
    /// Return does.
    pub(crate) fn scripted_open_in_new_tab(&mut self, url: &str) {
        self.open_command(CommandMode::NewTab);
        self.apply_outcome(CommandOutcome::OpenNewTab(url.to_owned()));
        self.command.close();
        self.render(ROWS_DURATION);
    }
}
