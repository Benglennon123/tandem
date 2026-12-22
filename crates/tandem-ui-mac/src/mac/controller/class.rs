//! The Objective-C class AppKit talks to: delegates, menu actions and event routing.

use super::*;

/// Instance variables of [`ChromeController`].
pub(crate) struct ControllerIvars {
    state: RefCell<Option<State>>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. Delegate methods match the AppKit
    // protocol signatures, and the RefCell ivar is only touched on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemChromeController"]
    #[ivars = ControllerIvars]
    pub(crate) struct ChromeController;

    impl ChromeController {
        #[unsafe(method(performChromeCommand:))]
        fn perform_command(&self, sender: Option<&NSMenuItem>) {
            if let Some(command) = sender.and_then(|s| Command::from_tag(s.tag())) {
                self.perform_via(command, crate::mac::usage::via_menu(self.mtm()));
            }
        }

        #[unsafe(method(performTabAction:))]
        fn perform_tab_action(&self, sender: Option<&NSMenuItem>) {
            let action = sender.and_then(|s| crate::model::tab_menu::TabAction::from_tag(s.tag()));
            if let Some(action) = action {
                self.with_state(|s| s.menu_action(action));
                self.flush_requests();
            }
        }

        /// The browser window sends whole screen here. See `fullscreen::window`.
        #[unsafe(method(toggleWholeScreen:))]
        fn toggle_whole_screen(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            self.with_state(State::toggle_fill_screen);
            self.flush_requests();
        }

        /// True while the window is in whole screen, for the menu item's title.
        #[unsafe(method(fillsScreen))]
        fn fills_screen(&self) -> bool {
            self.with_state(|s| s.window_fills_screen()).unwrap_or(false)
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            match Command::from_tag(item.tag()) {
                // A page covers the window. Its keys reach it, not the menu.
                Some(command) if self.with_state(|s| s.cover_blocks(command)) == Some(true) => {
                    false
                }
                Some(
                    command @ (Command::Find
                    | Command::FindNext
                    | Command::FindPrevious
                    | Command::CloseFind),
                ) => self.with_state(|s| s.find_enabled(command)).unwrap_or(false),
                // Out of sight while there is nothing to toggle. The key still
                // reaches here, so it works the moment there is.
                Some(Command::AddPanel | Command::TogglePanel) => {
                    show_when(item, self.with_state(|s| s.has_panels()).unwrap_or(false))
                }
                Some(Command::ToggleAgentPanel) => show_when(
                    item,
                    self.with_state(|s| s.has_agent_panel()).unwrap_or(false),
                ),
                _ => true,
            }
        }
    }

    unsafe impl NSObjectProtocol for ChromeController {}

    unsafe impl NSControlTextEditingDelegate for ChromeController {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            self.with_state(State::command_text_changed);
            self.flush_requests();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, selector: Sel) -> bool {
            let handled = self.with_state(|s| s.command_key(selector)).unwrap_or(false);
            self.flush_requests();
            handled
        }
    }

    unsafe impl NSTextFieldDelegate for ChromeController {}

    unsafe impl NSWindowDelegate for ChromeController {
        /// Back in sight, the active tab follows its page again.
        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn window_did_change_occlusion_state(&self, _notification: &NSNotification) {
            self.with_state(|s| s.sync_page_color());
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            self.with_state(|s| {
                s.back_in_sight();
                s.request(super::super::windows::WindowRequest::Focused);
            });
            self.flush_requests();
        }

        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn window_did_change_occlusion_state(&self, _notification: &NSNotification) {
            self.with_state(State::sight_changed);
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.with_state(|s| {
                s.pip_window_closing();
                s.window_closing();
                s.request(super::super::windows::WindowRequest::Closed);
            });
            self.flush_requests();
            let quit = self.with_state(|s| s.quit_on_close).unwrap_or(false);
            if quit {
                let mtm = self.mtm();
                NSApplication::sharedApplication(mtm).terminate(None);
            }
        }

        #[unsafe(method(window:willUseFullScreenPresentationOptions:))]
        fn window_full_screen_options(
            &self,
            _window: &NSWindow,
            proposed: NSApplicationPresentationOptions,
        ) -> NSApplicationPresentationOptions {
            // The window keeps an empty toolbar to inset the traffic lights. In
            // full screen macOS would pin it over the page as a grey band. Hide it
            // with the menu bar, so pointing at the top edge shows both, and the
            // green button to leave.
            proposed
                | NSApplicationPresentationOptions::AutoHideMenuBar
                | NSApplicationPresentationOptions::AutoHideToolbar
        }

        #[unsafe(method(windowDidEnterFullScreen:))]
        fn window_did_enter_full_screen(&self, _notification: &NSNotification) {
            // Fullscreen hides the traffic lights. Lay the toolbar out without them.
            self.with_state(|s| s.render(0.0));
        }

        #[unsafe(method(windowDidExitFullScreen:))]
        fn window_did_exit_full_screen(&self, _notification: &NSNotification) {
            self.with_state(|s| {
                s.window_left_fullscreen();
                s.render(0.0);
            });
        }
    }
);

impl ChromeController {
    /// Builds the window, views and controller for a browser model.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        browser: Browser,
        content: Box<dyn ContentSource>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ControllerIvars {
            state: RefCell::new(None),
        });
        // SAFETY: init is NSObject's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let ui = Timed::quiet("window views", || build_ui(mtm, &this));
        let find = find::FindBar::new(mtm, &this, &ui.root, &ui.command.scrim);
        let glance = glance::GlanceCard::new(mtm, &this, &ui.root, &ui.command.scrim);
        let tab_card = tab_card::TabCardView::new(mtm, &this, &ui.root, &ui.command.scrim);
        let downloads = downloads::DownloadsView::new(mtm, &this, &ui.sidebar, &ui.downloads_card);
        let closed = closed::ClosedPanelViews::new(mtm, &this, &ui.sidebar_bg);
        let panels =
            web_panels::Panels::new(mtm, &this, &ui.root, &ui.sidebar_host, &ui.sidebar_bg);
        let toast = toast::Toast::new(mtm, &ui.root);
        let hover_pill = link_hover::HoverPill::new(mtm, &ui.root);
        let shown_space = browser.active_space_index();
        *this.ivars().state.borrow_mut() = Some(State {
            mtm,
            browser,
            sidebar: Sidebar::default(),
            command: CommandBar::default(),
            content,
            tab_views: crate::model::PageViews::default(),
            view_profiles: HashMap::new(),
            hover: None,
            chrome_hover: None,
            drag: None,
            hold: hold::Holding::new(&this),
            split_drag: split_drag::SplitDrag::new(&this),
            tab_card,
            menu: tab_menu::TabMenu::default(),
            swipe: None,
            see_through: see_through::SeeThrough::new(&this),
            list_scroll: Default::default(),
            shown_space,
            quit_on_close: false,
            session: None,
            history: None,
            find,
            glance,
            quick: quick::QuickWindows::new(&this),
            ahead: ahead::AheadRunner::new(&this),
            tab_ahead: tab_ahead::TabAheadRunner::new(&this),
            downloads,
            closed,
            fullscreen: fullscreen::Fullscreen::new(&this),
            pip: pip::Pip::new(&this),
            lights: lights::Lights::default(),
            sidebar_shown: true,
            frames: crate::mac::frame_watch::FrameWatch::new(),
            idle: crate::model::IdleTabs::default(),
            row_spinners: crate::model::RowSpinners::default(),
            stale: crate::model::StaleTabs::default(),
            appearance: crate::model::Appearance::default(),
            link: None,
            requests: Vec::new(),
            deferred: Vec::new(),
            toast,
            hover_pill,
            site_icons: site_icons::SiteIconLink::new(&this),
            cover: cover::Cover::default(),
            panels,
            focus: sidebar_focus::FocusKeys::new(&this),
            announcer: crate::model::access::announce::Announcer::default(),
            ui,
        });
        this.with_state(|s| s.render(0.0));
        this
    }

    /// Runs `f` on the state. Returns `None` if the state is busy, which only
    /// happens if a content source calls back into the chrome while rendering.
    pub(crate) fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Option<R> {
        match self.ivars().state.try_borrow_mut() {
            Ok(mut guard) => guard.as_mut().map(f),
            Err(_) => {
                tracing::warn!("chrome update ignored: called back while rendering");
                None
            }
        }
    }

    /// Applies a command, as a menu item or shortcut would. Usage telemetry
    /// reads how it was asked for from the event being handled.
    pub(crate) fn perform(&self, command: Command) {
        self.perform_via(command, crate::mac::usage::via_now(self.mtm()));
    }

    /// Applies a command the human asked for by `via`.
    pub(crate) fn perform_via(&self, command: Command, via: tandem_telemetry::Via) {
        if self.with_state(|s| s.cover_blocks(command)) == Some(true) {
            return;
        }
        tandem_telemetry::record(tandem_telemetry::Event::CommandUsed {
            command: command.name(),
            via,
        });
        if command == Command::ClearBrowsingData {
            self.confirm_clear_history();
            return;
        }
        if command == Command::OpenSettings {
            open_settings(self.mtm(), sel!(showSettings:));
            return;
        }
        if matches!(
            command,
            Command::SignIn | Command::SignOut | Command::ShowAccount
        ) {
            crate::mac::account::run(command);
            return;
        }
        if command == Command::OpenAgents {
            open_settings(self.mtm(), sel!(showAgents:));
            return;
        }
        if matches!(command, Command::NewSpace | Command::RenameSpace) {
            self.prompt_space_name(command);
            return;
        }
        if let Command::SiteBlocking(on) = command {
            self.with_state(|s| s.active_site_blocking(on));
            return;
        }
        self.with_state(|s| s.perform(command));
        self.flush_requests();
    }
}

pub(super) fn handler(controller: &ChromeController) -> Handler {
    let weak = Weak::from(controller);
    Box::new(move |source, event| {
        let Some(controller) = weak.load() else {
            return false;
        };
        let handled = controller
            .with_state(|s| s.handle(source, event))
            .unwrap_or(false);
        controller.flush_requests();
        controller.show_tab_menu();
        handled
    })
}

/// Sends `action`, `showSettings:` or `showAgents:`, down the responder chain to the
/// app delegate, as the Settings menu item does.
fn open_settings(mtm: MainThreadMarker, action: objc2::runtime::Sel) {
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: both actions take one optional sender, and a nil target sends them
    // down the responder chain.
    let sent = unsafe { app.sendAction_to_from(action, None, None) };
    if !sent {
        tracing::warn!(?action, "nothing opened the page");
    }
}

/// Shows `item` only while `available`, keeping its key live while hidden so
/// AppKit still asks here when it is pressed. Returns `available`.
fn show_when(item: &NSMenuItem, available: bool) -> bool {
    item.setAllowsKeyEquivalentWhenHidden(true);
    item.setHidden(!available);
    available
}
