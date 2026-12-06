//! History for the controller: recording visits, the ⌘Y view, and the
//! "Clear browsing data" sheet.

use std::time::{Duration, SystemTime};

use block2::RcBlock;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSModalResponse,
};
use tandem_history::HistoryWriter;

use super::*;
use crate::model::HistoryLink;

/// How far back "Clear last hour" reaches.
const LAST_HOUR: Duration = Duration::from_secs(60 * 60);

impl State {
    /// Starts recording history through `writer` and feeds its store to the command bar.
    pub(crate) fn attach_history(&mut self, writer: Arc<HistoryWriter>) {
        self.command.set_history(Some(Arc::clone(writer.store())));
        // Read history on a worker thread, so typing never waits on SQLite.
        self.command.set_deferred_history(true);
        self.predict_attach(writer.store());
        self.history = Some(HistoryLink::new(writer));
    }

    /// Records a visit after a tab's page commits a URL.
    pub(super) fn history_url_committed(&mut self, tab: TabId) {
        let human = match &mut self.history {
            Some(history) => history.url_committed(&self.browser, tab),
            None => None,
        };
        if let Some(url) = human {
            self.predict_visit(&url);
        }
    }

    /// Stores a tab's new title against its recorded visit.
    pub(super) fn history_title_changed(&mut self, tab: TabId) {
        if let Some(history) = &mut self.history {
            history.title_changed(&self.browser, tab);
        }
    }

    /// Clears history since a time, or all of it, and forgets typed URLs.
    pub(crate) fn clear_history(&mut self, since: Option<SystemTime>) {
        self.browser.clear_typed();
        if let Some(history) = &self.history
            && let Err(error) = history.writer().clear(since)
        {
            tracing::warn!(%error, "could not clear history");
        }
        self.predict_cleared();
        self.command.forget_history();
        if self.command.is_open() {
            let query = self.command.query().to_owned();
            self.command.set_query(query, &self.browser);
        }
        self.render(0.0);
    }
}

impl ChromeController {
    /// Asks how much history to clear, as a sheet on the window, then clears it.
    ///
    /// A sheet rather than a modal loop, so page events keep reaching the chrome.
    pub(super) fn confirm_clear_history(&self) {
        let Some(window) = self.with_state(|s| s.window()) else {
            return;
        };
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str("Clear browsing history?"));
        alert.setInformativeText(&NSString::from_str(
            "Pages you and your agents visited are removed from history. \
             Open tabs, pinned tabs and cookies stay.",
        ));
        alert
            .addButtonWithTitle(&NSString::from_str("Clear last hour"))
            .setHasDestructiveAction(true);
        alert
            .addButtonWithTitle(&NSString::from_str("Clear all history"))
            .setHasDestructiveAction(true);
        alert.addButtonWithTitle(&NSString::from_str("Cancel"));

        let weak = Weak::from(self);
        let handler = RcBlock::new(move |response: NSModalResponse| {
            let since = if response == NSAlertFirstButtonReturn {
                SystemTime::now().checked_sub(LAST_HOUR)
            } else if response == NSAlertSecondButtonReturn {
                None
            } else {
                return;
            };
            if let Some(controller) = weak.load() {
                controller.with_state(|s| s.clear_history(since));
            }
        });
        alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
    }
}
