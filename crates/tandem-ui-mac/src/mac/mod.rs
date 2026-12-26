//! The AppKit layer. macOS only.
//!
//! [`BrowserChrome`] builds the window, sidebar, command bar and menu from a
//! [`Browser`] model, and shows each tab's page through a [`ContentSource`].
//!
//! This crate does not create `NSApplication`. The app does, so the CEF shell
//! can install its own `NSApplication` subclass first.

// AppKit is an Objective-C API. objc2 marks class definitions, message sends and
// some framework calls `unsafe`, so this module, and only this module, allows it.
// Each `unsafe` block says why it is sound.
#![allow(unsafe_code)]

mod access;
mod account;
mod app_delegate;
mod choice_menu;
mod connect;
mod content;
mod controller;
mod cover_watch;
mod cursor;
mod devtools_dock;
mod feedback;
mod frame_watch;
mod haptic;
mod history_swipe;
mod input_field;
mod key_alert;
mod latest;
mod main_queue;
mod menu;
mod on_screen;
mod page_veil;
mod path;
mod picture;
#[cfg(test)]
mod pointer_guard;
pub mod probe;
mod problem;
mod prompt;
mod quit;
mod replay;
mod settings;
mod style;
mod swipe_veil;
mod timing;
mod updater;
mod usage;
mod views;
mod window_frame;
mod windows;
mod zoom_badge;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSWindow,
};
use tandem_core::{Control, TabId};

pub use self::account::set_account_handler;
pub use self::app_delegate::{AppHooks, install_app_delegate};
pub use self::choice_menu::{MenuLine, pop_up_at_pointer};
pub use self::content::{ContentSource, PlaceholderBrowsers, PlaceholderContent};
pub(crate) use self::controller::CoverPage;
pub(crate) use self::controller::IconWatcher;
pub use self::controller::agent_center::{AgentsAction, AgentsPage, AgentsView, TabLabel};
use self::controller::profiles::MovedPage;
pub use self::controller::sign_in::SignInSpot;
use self::controller::{ChromeController, InputMonitor};
pub use self::controller::{CoverHost, QuickRoute};
pub use self::devtools_dock::DevToolsDock;
pub use self::feedback::{FeedbackForm, show_feedback};
pub use self::history_swipe::{SwipeWatch, watch_history_swipes};
pub use self::key_alert::{ask_key_notice, key_alert};
pub use self::menu::{apply_shortcuts, rebuild_menu_bar};
pub use self::page_veil::{PageVeil, appears_dark};
pub use self::picture::Picture;
pub use self::problem::{OnProblemAction, ProblemPage};
pub use self::prompt::{
    Choice, ChooserSpec, OnAnswer, PromptField, PromptRow, PromptSite, PromptSpec, TabPrompt,
};
pub use self::quit::hide_for_quit;
pub use self::settings::{
    LoginBook, OpenLogins, SettingsUi, is_default_browser, open_system_settings, set_logins,
    set_tailor_store,
};
pub use self::swipe_veil::SwipeVeil;
pub use self::updater::{
    WARM_UP_ARG, app_version, check_for_updates, on_update_ready, restart_to_update,
    set_automatic_updates, start_updater, updates_available,
};
pub use self::windows::{BrowserWindows, ContentFactory};
pub use self::zoom_badge::ZoomBadge;
use crate::model::{
    Browser, Command, DownloadUpdate, FindCount, NavState, Sidebar, Tab, WindowKind,
};
use crate::store::WindowSession;

/// The browser window and everything drawn around page content.
///
/// Keep it alive while the window is open: menu items and views point at it weakly.
pub struct BrowserChrome {
    controller: Retained<ChromeController>,
    /// Turns the human's clicks and typing on an agent's page into a takeover.
    _takeover: Option<InputMonitor>,
}

impl BrowserChrome {
    /// Builds the window for a browser model. Call on the main thread after
    /// `NSApplication` exists. The window is not shown until [`BrowserChrome::show`].
    #[must_use]
    pub fn new(mtm: MainThreadMarker, browser: Browser, content: Box<dyn ContentSource>) -> Self {
        let controller = ChromeController::new(mtm, browser, content);
        let takeover = controller.watch_human_input();
        Self {
            controller,
            _takeover: takeover,
        }
    }

    /// The window.
    #[must_use]
    pub fn window(&self) -> Option<Retained<NSWindow>> {
        self.controller.with_state(|s| s.window())
    }

    /// A handle the welcome and settings use to cover this window. It holds the
    /// window weakly. See [`SettingsUi::show`].
    #[must_use]
    pub fn cover_host(&self) -> CoverHost {
        CoverHost::new(&self.controller)
    }

    /// The icon tandem already has for the site of `url`, as image bytes that read in
    /// this window's appearance. Fetches nothing.
    #[must_use]
    pub fn site_icon(&self, url: &str) -> Option<std::sync::Arc<[u8]>> {
        self.cover_host().site_icon(url)
    }

    /// Runs `then` once, the first time the window is at least partly on screen.
    /// Launch timing uses it. A window that never shows never runs it.
    pub fn when_on_screen(&self, then: impl FnOnce() + 'static) {
        if let Some(window) = self.window() {
            on_screen::when_on_screen(&window, then);
        }
    }

    /// Where `tab`'s page sits, for a passkey or nearby sign-in it started. `None`
    /// if this window does not hold it. See [`crate::model::sign_in_gate`].
    #[must_use]
    pub fn sign_in_spot(&self, tab: TabId) -> Option<SignInSpot> {
        self.controller
            .with_state(|s| s.sign_in_spot(tab))
            .flatten()
    }

    /// The page loading ahead in `tab` asked for something it may not have
    /// before it is opened. The chrome drops it. See [`ContentSource::view_ahead`].
    pub fn ahead_refused(&self, tab: TabId) {
        self.controller.with_state(|s| s.ahead_refused(tab));
    }

    /// Starts the typing probe in this window if `TANDEM_TYPE_SCRIPT` names a
    /// script. A dev tool for timing the command bar in a background run.
    pub fn schedule_type_probe(&self) {
        controller::schedule_type_probe(&self.controller);
    }

    /// Starts the instant benchmark's driver in this window if
    /// `TANDEM_INSTANT_DRIVER` names a socket. A dev tool for timing the command
    /// bar and returning to tabs in a background run.
    pub fn schedule_instant_driver(&self) {
        controller::schedule_instant_driver(&self.controller);
    }

    /// Draws the window and hands its first frame to the window server now,
    /// instead of when the run loop next goes idle. At launch the window is built
    /// before the run loop starts, and Chromium's first tasks would otherwise run
    /// before it draws. Call after [`BrowserChrome::show`].
    pub fn draw_now(&self) {
        if let Some(window) = self.window() {
            window.displayIfNeeded();
            objc2_quartz_core::CATransaction::flush();
        }
    }

    /// Shows the window and makes it key.
    pub fn show(&self) {
        if let Some(window) = self.window() {
            window.makeKeyAndOrderFront(None);
        }
    }

    /// Installs the menu bar with every chrome shortcut.
    pub fn install_menu(&self, app: &NSApplication) {
        let mtm = MainThreadMarker::from(app);
        app.setMainMenu(Some(&menu::main_menu(mtm, &self.controller)));
    }

    /// Runs a command, exactly as its shortcut would.
    pub fn perform(&self, command: Command) {
        self.controller.perform(command);
    }

    /// Runs a command the human asked for by `via`, for usage telemetry.
    pub(crate) fn perform_via(&self, command: Command, via: tandem_telemetry::Via) {
        self.controller.perform_via(command, via);
    }

    /// Runs one step of the responsiveness benchmark's scripted session.
    pub fn run_scripted(&self, step: &crate::model::scripted_session::ScriptedStep) {
        use crate::model::scripted_session::ScriptedStep;
        match step {
            ScriptedStep::Command(command) => self.controller.perform(*command),
            ScriptedStep::CloseCommandBar => {
                self.controller
                    .with_state(|s| s.scripted_close_command_bar());
            }
            ScriptedStep::OpenInNewTab(url) => {
                self.controller
                    .with_state(|s| s.scripted_open_in_new_tab(url));
            }
        }
    }

    /// Shows a short calm confirmation at the top of the page, such as
    /// "Restart to apply". It fades on its own.
    pub fn show_notice(&self, message: &str) {
        self.controller.with_state(|s| s.show_notice(message));
    }

    /// Quits the app when the window closes. Off by default.
    pub fn set_quit_on_close(&self, quit: bool) {
        self.controller.with_state(|s| s.set_quit_on_close(quit));
    }

    /// Sets a tab's title, as its page reports it.
    pub fn set_tab_title(&self, tab: TabId, title: &str) {
        self.controller.with_state(|s| s.set_tab_title(tab, title));
    }

    /// Sets a tab's URL, as its page reports it after a link or redirect.
    pub fn set_tab_url(&self, tab: TabId, url: &str) {
        self.controller.with_state(|s| s.set_tab_url(tab, url));
    }

    /// True when a link the human clicked in `tab`, to `url`, should open in a new
    /// tab because the tab is a start point. See [`Tab::opens_link_in_new_tab`].
    ///
    /// [`Tab::opens_link_in_new_tab`]: crate::model::Tab::opens_link_in_new_tab
    #[must_use]
    pub fn opens_link_in_new_tab(&self, tab: TabId, url: &str) -> bool {
        self.controller
            .with_state(|s| s.opens_link_in_new_tab(tab, url))
            .unwrap_or(false)
    }

    /// Sets a tab's favicon from PNG bytes, as its page reports it.
    pub fn set_tab_favicon(&self, tab: TabId, png: Vec<u8>) {
        self.controller.with_state(|s| s.set_tab_favicon(tab, png));
    }

    /// Sets a tab's loading and history state, as its page reports it.
    pub fn set_tab_nav(&self, tab: TabId, nav: NavState) {
        self.controller.with_state(|s| s.set_tab_nav(tab, nav));
    }

    /// Shows the match count the tab's page reported for its find in page search.
    pub fn set_find_count(&self, tab: TabId, active: u32, total: u32) {
        self.controller
            .with_state(|s| s.set_find_count(tab, FindCount { active, total }));
    }

    /// The link under the pointer in a tab's page, as the page reports it.
    /// Empty when the pointer left the link.
    pub fn set_link_hover(&self, tab: TabId, url: &str) {
        self.controller.with_state(|s| s.set_link_hover(tab, url));
    }

    /// Sets whether a tab's page plays sound, as the page reports it.
    pub fn set_tab_audio(&self, tab: TabId, playing: bool) {
        self.controller
            .with_state(|s| s.set_tab_audio(tab, playing));
    }

    /// Sets the color a tab's page shows beside its row, `0xRRGGBB`, after
    /// [`ContentSource::ask_page_color`].
    pub fn set_tab_page_color(&self, tab: TabId, color: u32) {
        self.controller
            .with_state(|s| s.set_tab_page_color(tab, crate::tokens::Rgb::hex(color)));
    }

    /// A tab's page painted a new document for the first time.
    pub fn tab_painted(&self, tab: TabId) {
        self.controller.with_state(|s| s.tab_painted(tab));
    }

    /// A tab's page entered or left HTML fullscreen, such as a video player's
    /// fullscreen button. The page then covers the window, in native fullscreen.
    pub fn set_tab_fullscreen(&self, tab: TabId, fullscreen: bool) {
        self.controller
            .with_state(|s| s.set_tab_fullscreen(tab, fullscreen));
    }

    /// A tab's page asked for picture in picture or left it, or the video it would
    /// float when you leave it changed. See [`crate::model::pip`].
    pub fn picture_in_picture(&self, tab: TabId, event: crate::model::pip::PipEvent) {
        self.controller
            .with_state(|s| s.picture_in_picture(tab, event));
    }

    /// The song a tab's page plays changed, or its page went. The music player shows it
    /// when you leave the tab. See [`crate::model::music_player`].
    pub fn set_tab_track(&self, tab: TabId, track: Option<crate::model::music_player::Track>) {
        self.controller.with_state(|s| s.set_tab_track(tab, track));
    }

    /// The cover at `url` of the song a tab plays came as PNG bytes, or could not be had.
    pub fn set_tab_cover(&self, tab: TabId, url: &str, png: Option<Vec<u8>>) {
        self.controller
            .with_state(|s| s.set_tab_cover(tab, url, png));
    }

    /// A tab's page shows a prompt over itself. Goes back to the tab if its page
    /// waits behind its own picture in picture window, where nobody would see it.
    pub fn reveal_prompt(&self, tab: TabId) {
        self.controller.with_state(|s| s.pip_reveal(tab));
    }

    /// Closes the picture in picture window if it is key. Returns true if it did.
    #[must_use]
    pub fn close_key_pip(&self) -> bool {
        self.controller
            .with_state(|s| s.pip_close_key())
            .unwrap_or(false)
    }

    /// Another app came in front. Floats the video or call on screen here, if
    /// automatic picture in picture is on. Returns true if something floats.
    #[must_use]
    pub fn app_left(&self) -> bool {
        self.controller
            .with_state(|s| s.pip_app_left())
            .unwrap_or(false)
    }

    /// tandem is in front again. What [`Self::app_left`] floated comes home.
    pub fn app_returned(&self) {
        self.controller.with_state(|s| s.pip_app_returned());
    }

    /// What floats in picture in picture from this window: `Some(true)` for a call.
    #[must_use]
    pub(crate) fn pip_floats(&self) -> Option<bool> {
        self.controller.with_state(|s| s.pip_floats()).flatten()
    }

    /// Ends what floats here, as another window floats something now.
    pub(crate) fn pip_yield(&self) {
        self.controller.with_state(|s| s.pip_yield());
    }

    /// Says whether another window floats a call.
    pub(crate) fn pip_call_elsewhere(&self, call: bool) {
        self.controller.with_state(|s| s.pip_call_elsewhere(call));
    }

    /// Turns automatic picture in picture on or off: a video playing with sound
    /// floats when you leave its tab or tandem.
    pub fn set_auto_pip(&self, on: bool) {
        self.controller.with_state(|s| s.set_auto_pip(on));
    }

    /// Sets the web panels: their pages, widths and how they sit. The same in
    /// every normal window. Private windows have none.
    pub fn set_web_panels(&self, panels: tandem_settings::PanelSettings) {
        self.controller.with_state(|s| s.set_web_panels(panels));
        self.controller.flush_requests();
    }

    /// The web panels as this window holds them.
    #[must_use]
    pub fn web_panels(&self) -> Option<tandem_settings::PanelSettings> {
        self.controller.with_state(|s| s.web_panels())
    }

    /// Shows a download's progress in the Downloads list. `tab` is the tab that
    /// started it. A download an agent starts in its own tab is credited to it.
    pub fn download_changed(&self, tab: Option<TabId>, update: DownloadUpdate) {
        self.controller
            .with_state(|s| s.download_changed(tab, update));
    }

    /// Opens a tab for an agent in the active space's agent group, under the broker's
    /// ID, and loads its page. The human's view stays put. False if the window is gone.
    pub fn open_agent_tab(&self, tab: TabId, agent: &str, url: &str) -> bool {
        self.controller
            .with_state(|s| s.open_agent_tab(tab, agent, url))
            .is_some()
    }

    /// Closes a tab tandem opened for itself, such as the account sign-in tab.
    pub fn close_tab(&self, tab: TabId) {
        self.controller.with_state(|s| s.close_own_tab(tab));
    }

    /// Closes an agent's tab, once the agent closed it. Does nothing to the human's tabs.
    pub fn close_agent_tab(&self, tab: TabId) {
        self.controller.with_state(|s| s.close_agent_tab(tab));
    }

    /// The tabs in this window no agent holds, for an agent to take.
    #[must_use]
    pub fn human_tabs(&self) -> Vec<tandem_core::HumanTab> {
        self.controller
            .with_state(|s| s.browser().human_tabs())
            .unwrap_or_default()
    }

    /// Hands one of the human's tabs to an agent. False if no such tab is free.
    pub fn take_for_agent(&self, tab: TabId, agent: &str) -> bool {
        self.controller
            .with_state(|s| s.take_for_agent(tab, agent))
            .unwrap_or(false)
    }

    /// The agent let go of a tab it took. It goes back to the human, still open.
    pub fn give_back(&self, tab: TabId) {
        self.controller.with_state(|s| s.give_back(tab));
    }

    /// The agent let go of a tab it opened, as when it finished or disconnected. It
    /// stays open, done, with its trail and replay.
    pub fn agent_done(&self, tab: TabId) {
        self.controller.with_state(|s| s.agent_done(tab));
    }

    /// Shows `tab` and brings the window forward, as the agents page's Go to does.
    /// False if this window does not hold it.
    pub fn show_agent_tab(&self, tab: TabId) -> bool {
        let shown = self
            .controller
            .with_state(|s| s.show_agent_tab(tab))
            .unwrap_or(false);
        if shown {
            self.show();
        }
        shown
    }

    /// Brings `tab` to the front of this window without showing the window, as
    /// clicking its row does. False if this window lacks it. The day benchmark
    /// switches tabs with it.
    pub fn select_tab(&self, tab: TabId) -> bool {
        self.controller
            .with_state(|s| s.show_agent_tab(tab))
            .unwrap_or(false)
    }

    /// Takes an agent's tab or hands it back, as the agent panel's action does.
    pub fn set_agent_tab_control(&self, tab: TabId, to: Control) {
        self.controller
            .with_state(|s| s.set_agent_tab_control(tab, to));
    }

    /// The title and host of `tab`, if this window holds it.
    #[must_use]
    pub fn agent_tab_label(&self, tab: TabId) -> Option<TabLabel> {
        self.controller
            .with_state(|s| s.agent_tab_label(tab))
            .flatten()
    }

    /// Sets who controls an agent's tab, as the broker reports it.
    pub fn set_agent_control(&self, tab: TabId, control: Control) {
        self.controller.with_state(|s| s.set_control(tab, control));
    }

    /// Sets the line saying what the agent in `tab` is doing, as the agent said it.
    pub fn set_agent_task(&self, tab: TabId, task: &str) {
        self.controller.with_state(|s| s.set_agent_task(tab, task));
    }

    /// Adds a step an agent took to its tab's trail, as the broker reports it.
    pub fn agent_step(&self, tab: TabId, step: tandem_core::trail::Step) {
        self.controller.with_state(|s| s.agent_step(tab, step));
    }

    /// Adds a picture of an agent's tab after a step to its replay.
    pub fn agent_frame(&self, tab: TabId, frame: tandem_core::trail::Frame) {
        self.controller.with_state(|s| s.agent_frame(tab, frame));
    }

    /// Keeps frames for replays, or drops every one and stops keeping them.
    pub fn set_replay_frames(&self, on: bool) {
        self.controller.with_state(|s| s.set_replay_frames(on));
    }

    /// Sets the folder replay videos go in, for a demo or a test.
    pub fn set_replay_dir(&self, dir: std::path::PathBuf) {
        self.controller.with_state(|s| s.set_replay_dir(dir));
    }

    /// Folds the agent panel to its rail, or opens it again.
    pub fn toggle_agent_panel(&self) {
        self.controller.with_state(|s| s.toggle_trail());
    }

    /// Opens the active agent tab's replay, as "Replay" on the pill does.
    pub fn open_replay(&self) {
        self.controller.with_state(|s| s.open_replay());
    }

    /// Opens a tab in the active space and shows it, as a link to a new window would.
    pub fn open_tab(&self, url: &str) -> Option<TabId> {
        self.controller.with_state(|s| s.open_tab(url))
    }

    /// Opens a link from another app as a tab in the space `key` names, and shows that
    /// space. `None` when this window does not have it.
    pub fn open_in_space(&self, key: tandem_core::SpaceKey, url: &str) -> Option<TabId> {
        self.controller
            .with_state(|s| s.open_in_space(key, url))
            .flatten()
    }

    /// The window's spaces, for a link rule to name.
    #[must_use]
    pub fn link_spaces(&self) -> Vec<crate::model::link_rules::LinkSpace> {
        self.controller
            .with_state(|s| s.link_spaces())
            .unwrap_or_default()
    }

    /// Opens a link from another app in a quick window of its own, which can move
    /// into the active space as a tab. `front` shows it now, in front of other
    /// apps. Returns its window.
    pub fn open_quick_link(&self, url: &str, front: bool) -> Option<Retained<NSWindow>> {
        let window = self
            .controller
            .with_state(|s| s.open_quick_link(url))
            .flatten()?;
        if front {
            controller::show_quick_window(self.controller.mtm(), &window);
        }
        Some(window)
    }

    /// Runs `command` in this window's quick window if one is key. See [`QuickRoute`].
    #[must_use]
    pub fn quick_command(&self, command: Command) -> QuickRoute {
        self.controller
            .with_state(|s| s.quick_command(command))
            .unwrap_or(QuickRoute::NotQuick)
    }

    /// True when one of this window's quick windows is key.
    #[must_use]
    pub fn quick_is_key(&self) -> bool {
        self.controller
            .with_state(|s| s.quick_is_key())
            .unwrap_or(false)
    }

    /// Previews a Shift-clicked link from `opener`'s page in a Glance over it.
    pub fn open_glance(&self, opener: TabId, url: &str) {
        self.controller.with_state(|s| s.open_glance(opener, url));
    }

    /// Shows or hides the sidebar peek in compact mode, as the pointer at the left edge does.
    pub fn set_sidebar_peek(&self, peek: bool) {
        self.controller.with_state(|s| s.set_peek(peek));
    }

    /// Presses `tab`'s row and drags it to `x`, `y` in the window, from its top
    /// left, as the pointer does, and holds it there.
    pub fn hold_tab_at(&self, tab: TabId, x: f64, y: f64) {
        self.controller.hold_tab_at(tab, x, y);
    }

    /// Rests the pointer on `tab`'s row, so its card comes.
    pub fn rest_on_tab(&self, tab: TabId) {
        self.controller.rest_on_tab(tab);
    }

    /// Types into the open command bar, replacing its input.
    pub fn set_command_query(&self, query: &str) {
        self.controller.with_state(|s| s.set_command_query(query));
        self.controller.flush_requests();
    }

    /// Sets where the command bar sends text that is not a URL.
    pub fn set_search_engine(&self, engine: tandem_settings::SearchEngine) {
        self.controller.with_state(|s| s.set_search_engine(engine));
    }

    /// Turns live search suggestions in the command bar on or off.
    pub fn set_search_suggestions(&self, enabled: bool) {
        self.controller
            .with_state(|s| s.set_search_suggestions(enabled));
    }

    /// The URL that searches for `query` with the chosen engine.
    #[must_use]
    pub fn search_url(&self, query: &str) -> String {
        self.controller
            .with_state(|s| s.search_url(query))
            .unwrap_or_else(|| crate::model::input::search_url(query))
    }

    /// Forces light or dark mode for the window. `None` follows the system.
    pub fn set_dark_mode(&self, dark: Option<bool>) {
        if let Some(window) = self.window() {
            // SAFETY: reading immutable framework constants.
            let name = dark.map(|d| unsafe {
                if d {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            });
            let appearance = name.and_then(NSAppearance::appearanceNamed);
            window.setAppearance(appearance.as_deref());
        }
    }

    /// Saves this window to `store` from now on, debounced, after every change.
    /// Applies `sidebar`, as restored from the saved session, when given.
    pub fn save_session_to(&self, store: WindowSession, sidebar: Option<Sidebar>) {
        self.controller
            .with_state(|s| s.attach_session(store, sidebar));
    }

    /// Records every committed navigation through `writer` and offers its store in the
    /// command bar. Windows share one writer.
    pub fn record_history_to(&self, writer: std::sync::Arc<tandem_history::HistoryWriter>) {
        self.controller.with_state(|s| s.attach_history(writer));
    }

    /// Sets when idle human tabs give their page back. See [`crate::model::unload`].
    pub fn set_unload_policy(&self, policy: crate::model::UnloadPolicy) {
        self.controller.with_state(|s| s.set_unload_policy(policy));
    }

    /// Unloads tabs that have been off screen past the policy's time, archives
    /// tabs unused past the auto-archive time, and forgets closed tabs kept past
    /// their time. Call now and then, such as once a minute.
    /// `app_active` says whether tandem is the active app, for the tabs that unload
    /// while the human is away. Returns how many tabs unloaded.
    pub fn unload_idle_tabs(&self, app_active: bool) -> crate::model::Unloaded {
        self.controller
            .with_state(|s| {
                let unloaded = s.unload_idle_tabs(app_active);
                s.archive_stale_tabs();
                s.forget_old_closed();
                unloaded
            })
            .unwrap_or_default()
    }

    /// Loads the window's tabs that unloaded while the human was away, as the
    /// window coming into sight does. The day benchmark uses it.
    pub fn back_in_sight(&self) {
        self.controller.with_state(|s| s.back_in_sight());
    }

    /// Under memory pressure: unloads up to `count` hidden tabs whose pages hold
    /// the most memory. `sizes` is each process's footprint in bytes, by process ID.
    /// Returns how many unloaded. See [`crate::model::unload`].
    pub fn unload_largest_tabs(
        &self,
        sizes: &std::collections::HashMap<i32, u64>,
        count: usize,
    ) -> usize {
        self.controller
            .with_state(|s| s.unload_largest_tabs(sizes, count))
            .unwrap_or(0)
    }

    /// What the window's sidebar and panels hold, for the daily usage summary.
    #[must_use]
    pub fn usage_counts(&self) -> (crate::model::browser::UsageCounts, usize) {
        self.controller
            .with_state(|s| s.usage_counts())
            .unwrap_or_default()
    }

    /// Open tabs and the page views the window holds, for the leak check.
    /// See [`crate::model::pages`].
    #[must_use]
    pub fn page_counts(&self) -> crate::model::PageCounts {
        self.controller
            .with_state(|s| s.page_counts())
            .unwrap_or_default()
    }

    /// Marks the agents button with a `needs-you` dot while any agent, in any
    /// window, waits on the human.
    pub fn set_agents_need_you(&self, need: bool) {
        self.controller.with_state(|s| s.set_agents_need_you(need));
    }

    /// Redraws the account button on the tool shelf after a sign-in or
    /// sign-out, or the account turning on. See [`crate::model::account`].
    pub fn account_changed(&self) {
        self.controller.with_state(|s| s.account_changed());
    }

    /// Shows that `version` has downloaded and waits to install: a button on the
    /// tool shelf and a toast. See [`crate::model::update`].
    pub fn update_ready(&self, version: &str) {
        self.controller.with_state(|s| s.update_ready(version));
    }

    /// Sets how long closed tabs stay in the Closed list. `None` keeps them until
    /// tandem quits.
    pub fn set_keep_closed(&self, keep: Option<std::time::Duration>) {
        self.controller.with_state(|s| s.set_keep_closed(keep));
    }

    /// Sets how long a human tab may go unused before it is archived. `None`
    /// turns it off. See [`crate::model::archive`].
    pub fn set_archive_after(&self, after: Option<std::time::Duration>) {
        self.controller.with_state(|s| s.set_archive_after(after));
    }

    /// Applies the accent and agent activity settings and repaints the window.
    /// The theme is app wide, see [`apply_theme`].
    pub fn set_appearance(&self, appearance: crate::model::Appearance) {
        self.controller.with_state(|s| s.set_appearance(appearance));
    }

    /// Adds an import's Pinned folders and Essentials to this window without showing
    /// them. Returns what was added.
    pub fn apply_import(
        &self,
        setup: &crate::model::import_setup::ImportSetup,
    ) -> crate::model::browser::ImportedCounts {
        self.controller
            .with_state(|s| s.apply_import(setup))
            .unwrap_or_default()
    }

    /// A copy of the current browser model.
    #[must_use]
    pub fn browser(&self) -> Option<Browser> {
        self.controller.with_state(|s| s.browser().clone())
    }

    /// Normal or private. A window outside [`BrowserWindows`] is normal.
    #[must_use]
    pub fn kind(&self) -> WindowKind {
        self.controller.with_state(|s| s.kind()).unwrap_or_default()
    }

    /// True if this window holds `tab`.
    #[must_use]
    pub fn has_tab(&self, tab: TabId) -> bool {
        self.controller
            .with_state(|s| s.has_tab(tab))
            .unwrap_or(false)
    }

    /// Number of tabs in the window, across spaces.
    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.controller.with_state(|s| s.tab_count()).unwrap_or(0)
    }

    /// The names of the window's spaces, in order.
    #[must_use]
    pub fn space_names(&self) -> Option<Vec<String>> {
        self.controller.with_state(|s| {
            s.browser()
                .spaces()
                .iter()
                .map(|space| space.name().to_owned())
                .collect()
        })
    }

    /// Joins the window to a coordinator and styles it for its kind.
    pub(crate) fn link(&self, kind: WindowKind, hook: windows::Hook) {
        self.controller.with_state(|s| s.link_window(kind, hook));
    }

    /// Styles a window no coordinator owns as `kind`, for offscreen pictures of
    /// the chrome. Its requests for new windows go nowhere.
    pub fn style_as(&self, kind: WindowKind) {
        self.link(kind, std::rc::Rc::new(|_| {}));
    }

    /// Takes a tab and its page view out of this window.
    pub(crate) fn detach_tab(&self, tab: TabId) -> Option<(Tab, Option<MovedPage>)> {
        self.controller.with_state(|s| s.detach_tab(tab)).flatten()
    }

    /// Adds a tab moved in from another window and shows it.
    pub(crate) fn adopt_tab(&self, tab: Tab, page: Option<MovedPage>) {
        self.controller.with_state(|s| s.adopt_tab(tab, page));
    }

    /// Drops every page after the window closed.
    pub(crate) fn shut_down(&self) {
        self.controller.with_state(|s| s.shut_down());
    }
}

/// Forces light or dark mode for the whole app, settings included. `None`
/// follows the system. Does nothing off the main thread.
pub fn apply_theme(dark: Option<bool>) {
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::warn!("theme set off the main thread");
        return;
    };
    // SAFETY: reading immutable framework constants.
    let name = dark.map(|d| unsafe {
        if d {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    });
    let appearance = name.and_then(NSAppearance::appearanceNamed);
    NSApplication::sharedApplication(mtm).setAppearance(appearance.as_deref());
    tracing::info!(?dark, "theme");
}
