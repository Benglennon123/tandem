//! What the page and the broker report back: titles, URLs, favicons, control.

use super::*;
use crate::model::side_page::PageReport;

impl State {
    /// Sets a tab's title, as the page reports it.
    pub(crate) fn set_tab_title(&mut self, tab: TabId, title: &str) {
        if self.side_report(tab, PageReport::Title(title)) {
            return;
        }
        if self.browser.set_title(tab, title).is_ok() {
            self.history_title_changed(tab);
            self.refresh();
        }
    }

    /// Sets a tab's URL, as the page reports it after a link or redirect.
    pub(crate) fn set_tab_url(&mut self, tab: TabId, url: &str) {
        if self.side_report(tab, PageReport::Url(url)) {
            return;
        }
        self.opened_committed(tab);
        if self.browser.set_url(tab, url).is_ok() {
            self.clear_link_hover(tab);
            self.history_url_committed(tab);
            self.render(0.0);
            self.page_moved(tab);
        }
    }

    /// True when a link clicked in a start point should open in a new tab.
    pub(crate) fn opens_link_in_new_tab(&self, tab: TabId, url: &str) -> bool {
        self.browser
            .tab(tab)
            .is_some_and(|t| t.opens_link_in_new_tab(url))
    }

    /// Sets a tab's favicon from PNG bytes, as the page reports it.
    pub(crate) fn set_tab_favicon(&mut self, tab: TabId, png: Vec<u8>) {
        if self.holds_glance(tab)
            || self.holds_quick(tab)
            || self.holds_panel(tab)
            || self.holds_ahead(tab)
        {
            self.side_report(tab, PageReport::Favicon(png));
            return;
        }
        self.set_sidebar_favicon(tab, png);
    }

    /// Hands a page report to the Glance, a quick window, a web panel or the page
    /// loading ahead, when
    /// `tab` is theirs. Returns false for a sidebar tab.
    fn side_report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        if self.holds_glance(tab) {
            return self.glance_report(tab, report);
        }
        if self.holds_panel(tab) {
            return self.panel_report(tab, report);
        }
        if self.holds_ahead(tab) {
            return self.ahead_report(tab, report);
        }
        self.quick_report(tab, report)
    }

    fn set_sidebar_favicon(&mut self, tab: TabId, png: Vec<u8>) {
        let same = self
            .browser
            .tab(tab)
            .is_some_and(|t| t.favicon.as_deref() == Some(png.as_slice()));
        if !same && self.browser.set_favicon(tab, Some(png.into())).is_ok() {
            self.keep_favicons();
            self.refresh();
        }
    }

    /// Sets a tab's loading and history state, as the page reports it.
    pub(crate) fn set_tab_nav(&mut self, tab: TabId, nav: NavState) {
        if self.side_report(tab, PageReport::Nav(nav)) {
            return;
        }
        self.row_spinners.loading(tab, nav.loading);
        self.opened_nav(tab, nav);
        if self.browser.tab(tab).is_some_and(|t| t.nav != nav)
            && self.browser.set_nav(tab, nav).is_ok()
        {
            self.refresh();
            if !nav.loading {
                self.page_moved(tab);
            }
        }
    }

    /// The cheap update for a title, favicon or loading change: row text and icons,
    /// the address and the toolbar. No frame moves, so it skips layout, view
    /// creation and the animation group that [`State::render`] runs. Pages report
    /// these many times a second while loading.
    fn refresh(&mut self) {
        let _timed = super::Timed::start("refresh");
        self.update_rows();
        self.update_address();
        self.update_toolbar();
        self.save_session();
    }

    /// Opens a tab in the active space and shows it.
    pub(crate) fn open_tab(&mut self, url: &str) -> TabId {
        let tab = self.browser.open_tab(url, "");
        self.render(ROWS_DURATION);
        tab
    }

    /// Shows or hides the compact mode peek directly.
    pub(crate) fn set_peek(&mut self, peek: bool) {
        if self.sidebar.set_peeking(peek) {
            self.render(PEEK_DURATION);
        }
    }

    /// Turns the command bar's live search suggestions on or off.
    pub(crate) fn set_search_suggestions(&mut self, enabled: bool) {
        self.command.set_suggestions_enabled(enabled);
    }

    /// Sets the command bar's search engine.
    pub(crate) fn set_search_engine(&mut self, engine: tandem_settings::SearchEngine) {
        self.command.set_search_engine(engine);
    }

    /// The search URL for `query` with the chosen engine.
    pub(crate) fn search_url(&self, query: &str) -> String {
        self.command.search_engine().search_url(query.trim())
    }

    /// Replaces the command bar's input, as if typed.
    pub(crate) fn set_command_query(&mut self, query: &str) {
        if self.command.is_open() {
            self.ui.command.completion.clear();
            self.ui
                .command
                .field
                .setStringValue(&NSString::from_str(query));
            self.command.set_query(query, &self.browser);
            self.render(0.0);
        }
    }

    /// Sets who controls an agent's tab, as the broker reports it.
    pub(crate) fn set_control(&mut self, tab: TabId, control: Control) {
        if self.browser.set_control(tab, control).is_ok() {
            self.render(FADE_DURATION);
        }
    }

    /// Opens a tab for an agent in the active space, under the broker's ID. The
    /// human's view stays put. Its page loads now, shown or not, so the agent can
    /// drive it at once.
    pub(crate) fn open_agent_tab(&mut self, tab: TabId, agent: &str, url: &str) {
        self.browser.open_agent_tab_as(tab, agent, url, "");
        if let Some(model) = self.browser.tab(tab).cloned() {
            let (mtm, profile) = (self.mtm, self.browser.profile_of(tab));
            let content = &mut self.content;
            self.tab_views
                .view_for(tab, || content.view_for_tab(&model, profile, mtm));
            self.note_view_profile(tab);
        }
        self.render(ROWS_DURATION);
    }

    /// Closes a tab tandem opened for itself, such as the account sign-in tab.
    pub(crate) fn close_own_tab(&mut self, tab: TabId) {
        if self.browser.tab(tab).is_some() {
            self.close_tab(tab);
            self.render(ROWS_DURATION);
        }
    }

    /// Closes an agent's tab because the agent closed it, or its page went away. A
    /// tab the agent took from the human is never closed here.
    pub(crate) fn close_agent_tab(&mut self, tab: TabId) {
        if self
            .browser
            .tab(tab)
            .is_some_and(crate::model::Tab::in_agent_group)
        {
            self.close_tab(tab);
            self.note_agent_closed(tab);
            self.render(ROWS_DURATION);
        }
    }

    /// Hands one of the human's tabs to `agent`. Its page loads now if it had none,
    /// so the agent can drive it at once. The human's view stays put.
    pub(crate) fn take_for_agent(&mut self, tab: TabId, agent: &str) -> bool {
        if let Err(error) = self.browser.take_for_agent(tab, agent) {
            tracing::info!(%tab, %error, "tab not taken");
            return false;
        }
        if self.is_on_screen(tab) {
            // It may have unloaded while the human was away. It gets its page back.
            self.back_in_sight();
        }
        if let Some(model) = self.browser.tab(tab).cloned() {
            let (mtm, profile) = (self.mtm, self.browser.profile_of(tab));
            let content = &mut self.content;
            self.tab_views
                .view_for(tab, || content.view_for_tab(&model, profile, mtm));
            self.note_view_profile(tab);
        }
        self.render(FADE_DURATION);
        true
    }

    /// The agent let go of a tab it took. It is the human's again, still open. One an
    /// agent had opened is done again.
    pub(crate) fn give_back(&mut self, tab: TabId) {
        if self.browser.give_back(tab) || self.browser.agent_done(tab) {
            self.render(FADE_DURATION);
        }
    }

    /// The agent said what it is doing. Its tab's panel shows the line at its top.
    pub(crate) fn set_agent_task(&mut self, tab: TabId, task: &str) {
        if self.browser.set_agent_task(tab, task) {
            self.render(FADE_DURATION);
        }
    }

    /// The agent let go of a tab it opened. It stays open and done, the human's now.
    pub(crate) fn agent_done(&mut self, tab: TabId) {
        if self.browser.agent_done(tab) {
            self.render(FADE_DURATION);
        }
    }
}
