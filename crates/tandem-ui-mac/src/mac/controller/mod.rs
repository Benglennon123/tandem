//! The controller: owns the model and the views, and keeps them in step.
//!
//! Every change goes the same way. An event or command updates the model, then
//! [`State::render`] makes the views match it. Rendering is idempotent: it
//! creates missing views, removes stale ones, then sets every frame inside one
//! Core Animation group. Animations fall out of that: a frame that changed
//! slides, one that did not stays put.
//!
//! [`State`] is one type, but its methods live in one module per part of the
//! chrome, so each part can grow without touching the others:
//!
//! - `class`: the Objective-C class, its delegates and the event handler glue.
//! - `events`: routes view events to the part that owns them.
//! - `ui`: the window and shared views, built once.
//! - `sidebar`, `rows`, `sidebar_input`: sidebar pages, rows, and pointer and swipe.
//! - `essentials`: the grid of Essentials tiles above every space.
//! - `folders`: folder rows in the Pinned section, and the rename prompt.
//! - `tab_drag`: dragging a tab to reorder, pin, or move it to another space,
//!   and dragging a tile or a folder.
//! - `split_card`: the card a dragged tab becomes, and the empty pane it opens.
//! - `split_drag`: holding a dragged tab over the page to open it in split view.
//! - `tab_card`: the card beside a row the pointer rests on, to pin and split.
//! - `tab_icon`: a tab's icon on such a card.
//! - `tab_menu`: the tab row's context menu and the tab actions it runs.
//! - `profiles`: the space menu, the profile sheet, and reloading pages whose
//!   space changed profile.
//! - `pinned_marker`: the way back on a pinned tab that left its pinned page.
//! - `recent`: ending a Ctrl+Tab cycle when Control comes up.
//! - `toolbar`: toolbar buttons and the address bar.
//! - `pill`: the control pill over an agent's page.
//! - `trail`: the card under the pill that shows what the agent did in the tab.
//! - `approval`: the agent's ask in the panel's steps, or in a card over the page
//!   while the panel is folded. The model is `model::approval`.
//! - `replay`: the card over the page that plays a video of the agent's steps.
//! - `command`: the command bar. `command_feed`: its history rows, suggestions
//!   and inline completion, which arrive from other threads.
//! - `toast`: brief confirmations, such as a copied link.
//! - `link_hover`: the pill that shows the link under the pointer.
//! - `updates`: what pages and the broker report back.
//! - `downloads`: the downloads button on the tool shelf and the card it opens.
//! - `closed`: the Closed panel and list, and reopening a closed tab.
//! - `multi`: what a window does for the multi-window coordinator in `mac::windows`.
//! - `pages`: closing tabs and letting go of their page views, and the leak check.
//!   The model is `model::pages`.
//! - `unload`: giving idle tabs' pages back. The model is `model::unload`.
//! - `archive`: closing long unused tabs. The model is `model::archive`.
//! - `appearance`: theme, accent and agent activity from the settings.
//! - `glance`: a Shift-clicked link previewed in a card over the page.
//! - `pip`: a tab's video in a floating picture in picture window. The model is
//!   `model::pip`.
//! - `quick`: links from other apps, each in a small window of its own.
//! - `split`: two tabs' pages side by side. The model is `model::split`.
//! - `cover`: the welcome, or settings and the agents page (`agent_center`) on the page
//!   sheet. The models are `model::welcome`, `settings_page` and `agent_center`.
//! - `web_panels`: small web pages docked beside the page. The model is
//!   `model::web_panel`.
//!
//! A new chrome feature, such as a find bar or a downloads list, gets its own
//! module here with its views, its build function and its `impl State` block.
//! This file keeps only the state, commands and the render pass.

mod access;
mod account_button;
pub(crate) mod agent_center;
mod agent_rows;
mod agents_button;
mod ahead;
mod alpha_tag;
mod appearance;
mod approval;
mod archive;
mod audio;
mod class;
mod closed;
mod command;
mod command_feed;
mod cover;
mod cut;
mod downloads;
mod essentials;
mod events;
mod find;
mod folders;
mod fullscreen;
mod glance;
mod glass;
mod history;
mod hold;
mod imported;
mod instant_driver;
mod lights;
mod link_hover;
mod multi;
mod pages;
pub(crate) mod pill;
mod pinned_marker;
mod pip;
mod pointer;
mod private_window;
mod profiles;
mod quick;
mod recent;
mod replay;
mod rows;
mod scripted;
mod see_through;
mod session;
mod sidebar;
mod sidebar_focus;
mod sidebar_input;
mod sidebar_scroll;
pub(crate) mod sign_in;
mod site_icons;
mod space_name;
mod spaces;
mod split;
mod split_card;
mod split_drag;
mod split_group;
mod strip;
mod swipe;
mod tab_ahead;
mod tab_card;
mod tab_drag;
mod tab_icon;
mod tab_menu;
mod takeover;
mod toast;
mod toolbar;
mod trail;
mod type_probe;
mod ui;
mod unload;
mod update_button;
mod updates;
mod web_panels;

pub(crate) use self::class::ChromeController;
use self::class::*;
use self::command::*;
pub use self::cover::CoverHost;
pub(crate) use self::cover::CoverMode;
pub(crate) use self::instant_driver::schedule_from_env as schedule_instant_driver;
pub(crate) use self::multi::WindowLink;
use self::pill::*;
pub use self::quick::QuickRoute;
pub(crate) use self::quick::show_quick_window;
use self::rows::*;
use self::sidebar::*;
pub(crate) use self::site_icons::IconWatcher;
use self::tab_drag::Drag;
pub(crate) use self::takeover::InputMonitor;
pub(crate) use self::toast::copy_to_clipboard;
use self::toolbar::*;
pub(crate) use self::type_probe::schedule_from_env as schedule_type_probe;
use self::ui::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObjectProtocol, ProtocolObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationPresentationOptions, NSAutoresizingMaskOptions, NSControl,
    NSControlSize, NSControlTextEditingDelegate, NSImage, NSImageScaling, NSImageView, NSMenuItem,
    NSProgressIndicator, NSProgressIndicatorStyle, NSTextField, NSTextFieldDelegate, NSTextView,
    NSTitlebarSeparatorStyle, NSToolbar, NSView, NSWindow, NSWindowButton, NSWindowDelegate,
    NSWindowStyleMask, NSWindowTitleVisibility, NSWindowToolbarStyle,
};
use objc2_foundation::{NSData, NSNotification, NSObject, NSPoint, NSRect, NSSize, NSString};
use tandem_core::{Control, TabId};

use super::content::ContentSource;
use super::style::{
    self, COMPACT_DURATION, FADE_DURATION, PEEK_DURATION, ROWS_DURATION, SPACE_DURATION, animate,
    animate_eased, animate_then, breathe, center_text, color, font, label, ns_rect, place_label,
    set_text, symbol, symbol_view, text_width,
};
use super::timing::Timed;
use super::views::{
    EventView, Fill, Handler, Outline, Pointer, ScrollPhase, Source, Surface, ViewEvent,
};
use crate::model::layout::{
    self, ADDRESS_RADIUS, COMMAND_FOOTER_HEIGHT, COMMAND_HEADER_HEIGHT, COMMAND_INPUT_HEIGHT,
    ChromeHit, ChromeLayout, Rect, SPACE_TOP, SidebarChrome, SidebarHit, SidebarItem,
    ToolbarButton,
};
use crate::model::sidebar::SidebarSide;
use crate::model::{
    Browser, Command, CommandBar, CommandMode, CommandOutcome, NavState, Section, Sidebar, SpaceId,
};
use crate::tokens::motion::{self, Ease};
use crate::tokens::{Color, Face, HAIRLINE, SHEET_OUTLINE, TypeStyle, Weight, radius, space, text};

/// Model plus views. Lives in the controller's `RefCell`.
pub(crate) struct State {
    mtm: MainThreadMarker,
    browser: Browser,
    sidebar: Sidebar,
    command: CommandBar,
    content: Box<dyn ContentSource>,
    /// Every page view the window holds, the Glance's included. See `pages`.
    tab_views: crate::model::PageViews<Retained<NSView>>,
    /// The profile each page in `tab_views` was made in.
    view_profiles: profiles::ViewProfiles,
    hover: Option<SidebarHit>,
    chrome_hover: Option<ChromeHit>,
    drag: Option<Drag>,
    /// Holding a dragged tab over a row: folders a tab, opens a folder.
    hold: hold::Holding,
    /// A tab held over the page, and the split it would make.
    split_drag: split_drag::SplitDrag,
    tab_card: tab_card::TabCardView,
    /// The tab row's context menu.
    menu: tab_menu::TabMenu,
    swipe: Option<swipe::Tracked>,
    /// The page's color, seen through the active tab.
    see_through: see_through::SeeThrough,
    /// How far each space's tab list is scrolled.
    list_scroll: crate::model::sidebar_scroll::SidebarScroll,
    shown_space: usize,
    quit_on_close: bool,
    session: Option<crate::store::WindowSession>,
    history: Option<crate::model::HistoryLink>,
    find: find::FindBar,
    glance: glance::GlanceCard,
    /// Links from other apps, each in a small window of its own.
    quick: quick::QuickWindows,
    /// The command bar's top match, warmed and loaded ahead.
    ahead: ahead::AheadRunner,
    /// Unloaded tabs loading again under a resting pointer.
    tab_ahead: tab_ahead::TabAheadRunner,
    downloads: downloads::DownloadsView,
    /// The Closed panel the bin opens over the tab list.
    closed: closed::ClosedPanelViews,
    /// The page in HTML fullscreen, and the window state it changed.
    fullscreen: fullscreen::Fullscreen,
    /// The video floating in picture in picture, and every tab's video.
    pip: pip::Pip,
    /// The window's traffic lights, which slide with the sidebar.
    lights: lights::Lights,
    /// Whether the sidebar showed after the last render, to pick the curve.
    sidebar_shown: bool,
    /// Times chrome actions from their input to the frame that shows them.
    frames: crate::mac::frame_watch::FrameWatch,
    /// When loaded tabs left the screen, for idle unloading.
    idle: crate::model::IdleTabs,
    /// Tabs whose page comes back on its own, so their row does not spin.
    row_spinners: crate::model::RowSpinners,
    /// When tabs were last on screen, for auto-archive.
    stale: crate::model::StaleTabs,
    /// Theme, accent and agent activity from the settings.
    appearance: crate::model::Appearance,
    /// Set when the window belongs to a multi-window coordinator.
    link: Option<WindowLink>,
    /// Requests for the coordinator, handed over once the state is free.
    requests: Vec<super::windows::WindowRequest>,
    /// Commands chosen in the command bar, run once the state is free.
    deferred: Vec<(Command, tandem_telemetry::Via)>,
    toast: toast::Toast,
    /// The link under the pointer, at the bottom left of the page.
    hover_pill: link_hover::HoverPill,
    /// How site icons find their way back to this window.
    site_icons: site_icons::SiteIconLink,
    /// The welcome or settings, while they cover the window.
    cover: cover::Cover,
    /// Web panels docked beside the page.
    panels: web_panels::Panels,
    /// Where the keys are in the sidebar, after F6.
    focus: sidebar_focus::FocusKeys,
    /// What VoiceOver last heard about each agent tab, to say only what changed.
    announcer: crate::model::access::announce::Announcer,
    ui: Ui,
}

impl State {
    /// The window.
    pub(crate) fn window(&self) -> Retained<NSWindow> {
        self.ui.window.clone()
    }

    /// The browser model.
    pub(crate) fn browser(&self) -> &Browser {
        &self.browser
    }

    /// Quit the app when the window closes.
    pub(crate) fn set_quit_on_close(&mut self, quit: bool) {
        self.quit_on_close = quit;
    }

    pub(crate) fn perform(&mut self, command: Command) {
        tracing::debug!(?command, "chrome command");
        if self.cover_takes(command) {
            return;
        }
        if let Some(action) = timed_action(command) {
            self.frames.begin(&self.ui.root, action);
        }
        // From the key press to the bar on screen.
        let _timed = matches!(
            command,
            Command::NewTab | Command::EditUrl | Command::ShowHistory | Command::ShowClosedTabs
        )
        .then(|| Timed::start("command bar open"));
        let active = self.browser.active_tab().map(|t| t.id);
        let duration = match command {
            Command::NewTab => {
                self.open_command(CommandMode::NewTab);
                0.0
            }
            Command::EditUrl => {
                let mode = active.map_or(CommandMode::NewTab, CommandMode::EditUrl);
                self.open_command(mode);
                0.0
            }
            Command::CloseTab => {
                if let Some(tab) = active {
                    self.close_tab(tab);
                }
                ROWS_DURATION
            }
            Command::ReopenClosedTab => {
                if let Some(ago) = self.browser.last_closed_ago() {
                    tandem_telemetry::record(tandem_telemetry::Event::TabReopened {
                        since_close_ms: u64::try_from(ago.as_millis()).unwrap_or(u64::MAX),
                    });
                }
                self.browser.reopen_closed();
                SPACE_DURATION
            }
            Command::SelectTab(n) => {
                self.browser.select_number(n);
                0.0
            }
            Command::NextTab => {
                self.browser.cycle_tab(true);
                0.0
            }
            Command::PreviousTab => {
                self.browser.cycle_tab(false);
                0.0
            }
            Command::RecentTab | Command::RecentTabForward => {
                self.browser.cycle_recent(command == Command::RecentTab);
                0.0
            }
            Command::DuplicateTab => {
                if let Some(tab) = active {
                    self.tab_action(tab, crate::model::tab_menu::TabAction::Duplicate);
                }
                ROWS_DURATION
            }
            Command::ToggleEssential => {
                if let Some(tab) = active {
                    let _ = self.browser.toggle_essential(tab);
                }
                ROWS_DURATION
            }
            Command::TogglePin => {
                // An Essential stays in the grid. "Remove from Essentials" takes it out.
                if let Some(tab) = active.filter(|t| !self.browser.is_essential(*t)) {
                    let pinned = self
                        .browser
                        .active_space()
                        .position(tab)
                        .is_some_and(|(s, _)| s == Section::Pinned);
                    let _ = self.browser.set_pinned(tab, !pinned);
                }
                ROWS_DURATION
            }
            Command::SelectSpace(n) => {
                self.browser.switch_space(usize::from(n.max(1)) - 1);
                SPACE_DURATION
            }
            Command::NextSpace => {
                self.browser.cycle_space(true);
                SPACE_DURATION
            }
            Command::PreviousSpace => {
                self.browser.cycle_space(false);
                SPACE_DURATION
            }
            Command::ToggleCompact => {
                self.sidebar.toggle_compact();
                COMPACT_DURATION
            }
            Command::ShowHistory => {
                self.open_command(CommandMode::History);
                0.0
            }
            Command::ShowClosedTabs => self.show_closed_tabs(),
            Command::ShowDownloads => self.show_downloads(),
            // The controller handles these before they reach the state.
            Command::OpenSettings
            | Command::OpenAgents
            | Command::SignIn
            | Command::SignOut
            | Command::ShowAccount
            | Command::ClearBrowsingData
            | Command::NewSpace
            | Command::RenameSpace
            | Command::SiteBlocking(_) => return,
            Command::ToggleMute => {
                if let Some(tab) = active {
                    self.toggle_mute(tab);
                }
                0.0
            }
            Command::Find | Command::FindNext | Command::FindPrevious | Command::CloseFind => {
                self.find_command(command);
                return;
            }
            Command::NewWindow | Command::NewPrivateWindow => {
                self.request_window(command);
                return;
            }
            Command::CopyUrl => {
                self.copy_url();
                return;
            }
            Command::CopyMarkdownUrl => {
                self.copy_markdown_url();
                return;
            }
            Command::Split(split) => self.split_command(split),
            Command::AddPanel => {
                self.add_panel_from_active();
                return;
            }
            Command::TogglePanel => {
                self.toggle_any_panel();
                return;
            }
            Command::ToggleAgentPanel => {
                if self.has_agent_panel() {
                    self.toggle_trail();
                }
                return;
            }
            Command::FocusSidebar => {
                self.toggle_sidebar_focus();
                return;
            }
            // Back, forward, reload, stop, zoom, print and DevTools: the page's job.
            page => {
                debug_assert!(page.is_page_command());
                if let Some(tab) = active {
                    self.content.page_command(tab, command);
                }
                return;
            }
        };
        self.render(duration);
    }

    /// Makes the views match the model. Frame changes animate over `duration`.
    pub(crate) fn render(&mut self, duration: f64) {
        tracing::trace!(
            space = self.browser.active_space_index(),
            duration,
            "render"
        );
        let active = self.browser.active_tab().map(|t| t.id);
        let switching = self.ui.mounted.as_ref().map(|m| m.0) != active;
        if switching && !self.frames.started_now() {
            self.frames
                .begin(&self.ui.root, tandem_responsiveness::Action::TabSwitch);
        }
        let _timed = Timed::start(if switching { "tab switch" } else { "render" });
        let reduce = style::reduce_motion();
        let space_changed = self.shown_space != self.browser.active_space_index();
        let duration = match (reduce, space_changed) {
            (true, _) => 0.0,
            // A thrown space brings its own time. Anything shorter gets the full slide.
            (false, true) if duration < motion::SETTLE => SPACE_DURATION,
            (false, true) => duration,
            (false, false) => duration,
        };

        let bounds = self.ui.root.bounds().size;
        let mut chrome = layout::chrome_layout(
            bounds.width,
            bounds.height,
            &self.sidebar,
            self.window_fullscreen(),
        );
        self.cover_lights(&mut chrome);
        let chrome = self.docked(chrome);

        self.sync_fullscreen();
        // Create and remove views with no animation, so new rows appear in place.
        let sidebar_timed = Timed::start("sidebar sync");
        Timed::quiet("sidebar rows", || self.sync_pages(&chrome));
        self.settle_sidebar_focus();
        self.settle_list_scroll(&chrome);
        self.adopt_split_mate();
        Timed::quiet("mount tab", || self.mount_active_tab());
        self.sync_pip();
        self.cover_follow();
        self.update_rows();
        self.update_panel_bar();
        self.ask_site_icons();
        self.update_address();
        self.update_fills();
        self.update_toolbar();
        self.sync_downloads();
        self.sync_closed_panel();
        self.update_access();
        drop(sidebar_timed);

        // Ease in when the sidebar goes away, ease out when it comes or stays.
        let visible = self.sidebar.is_visible();
        let ease = self
            .closed_ease()
            .unwrap_or_else(|| Ease::for_change(self.sidebar_shown, visible));
        self.sidebar_shown = visible;
        let top = self.chrome_for(&chrome);
        animate_eased(duration, ease, || self.apply_frames(&chrome, &top));
        if reduce && space_changed {
            // Reduce Motion: no slide. Fade the new space in instead.
            if let Some(page) = self.active_page_view() {
                page.setAlphaValue(0.0);
                animate(FADE_DURATION, || page.setAlphaValue(1.0));
            }
        }
        self.shown_space = self.browser.active_space_index();
        self.save_session();

        self.sync_lights(&chrome, duration);
        self.sync_pill(&chrome);
        self.sync_trail(&chrome);
        self.sync_approval();
        self.sync_replay(&chrome);
        self.sync_split(&chrome);
        self.sync_split_drag();
        self.sync_web_panel();
        self.sync_find(&chrome);
        self.sync_glance(&chrome);
        self.sync_command(&chrome);
        self.sync_link_hover();
        self.sync_tab_card();
        self.sync_page_color();
    }

    fn apply_frames(&self, chrome: &ChromeLayout, top: &SidebarChrome) {
        let ui = &self.ui;
        let root = ui.root.bounds();
        ui.backdrop.setFrame(root);

        // Page content.
        // The page sheet sits flat on the paper. Only floating surfaces cast a shadow.
        ui.card.setFrame(ns_rect(chrome.content));
        ui.card.set_radius(chrome.content_radius);
        let inner = Rect::new(0.0, 0.0, chrome.content.width, chrome.content.height);
        ui.clip.setFrame(ns_rect(inner));
        let ring = layout::corner_ring(inner.width, inner.height, chrome.content_radius);
        ui.corners.setFrame(ns_rect(ring.frame));
        ui.corners.set_radius(ring.radius);
        self.apply_sidebar_frames(chrome);
        self.apply_toolbar_frames(top);
    }
}

/// The action a command is timed as, from its input to the frame that shows it.
/// Tab switches are timed in `render`, whatever started them.
fn timed_action(command: Command) -> Option<tandem_responsiveness::Action> {
    use tandem_responsiveness::Action;
    match command {
        Command::NewTab | Command::EditUrl | Command::ShowHistory => Some(Action::CommandBarOpen),
        Command::CloseTab => Some(Action::CloseTab),
        Command::Split(crate::model::split::SplitCommand::Toggle) => Some(Action::SplitToggle),
        Command::ToggleCompact => Some(Action::SidebarToggle),
        _ => None,
    }
}
