//! The first-run welcome, inside the browser window.
//!
//! The welcome's view is built by `mac::settings::welcome`, which shares the
//! settings window's sections. This module hosts it: it covers the whole window,
//! above the sidebar, the page and the command bar, and fades in and out. While
//! it shows, the sidebar does not peek and chrome commands wait, but the traffic
//! lights stay so the window can still close. When it closes on an empty window,
//! the command bar opens, so the human starts by typing where to go.

use super::*;

/// The welcome's view, while it covers the window.
#[derive(Default)]
pub(super) struct WelcomeOverlay {
    view: Option<Retained<NSView>>,
}

impl State {
    /// True while the welcome covers the window.
    pub(super) fn welcome_open(&self) -> bool {
        self.welcome.view.is_some()
    }

    /// True when a command should wait because the welcome covers the window.
    /// Opening another window still works.
    pub(super) fn welcome_blocks(&self, command: Command) -> bool {
        self.welcome_open() && !matches!(command, Command::NewWindow | Command::NewPrivateWindow)
    }

    /// Keeps the traffic lights while the welcome shows, even with the sidebar closed.
    pub(super) fn welcome_lights(&self, chrome: &mut ChromeLayout) {
        if self.welcome_open() && !self.window_fullscreen() {
            chrome.traffic_lights = true;
        }
    }

    /// Covers the window with `view`, replacing any welcome already there.
    fn show_welcome(&mut self, view: &NSView) {
        if let Some(old) = self.welcome.view.take() {
            old.removeFromSuperview();
        }
        self.command.close();
        let root = &self.ui.root;
        view.setFrame(root.bounds());
        view.setAutoresizingMask(fill_mask());
        view.setAlphaValue(0.0);
        // Above every other view, the command bar included.
        root.addSubview(view);
        self.welcome.view = Some(objc2::Message::retain(view));
        // Return and Escape go to the welcome.
        self.ui.window.makeFirstResponder(Some(view));
        self.render(0.0);
        animate(FADE_DURATION, || view.setAlphaValue(1.0));
        tracing::info!("welcome shown");
    }

    /// Fades the welcome out. An empty window then opens the command bar.
    fn close_welcome(&mut self) {
        let Some(view) = self.welcome.view.take() else {
            return;
        };
        let gone = view.clone();
        animate_then(
            ROWS_DURATION,
            Ease::In,
            || view.setAlphaValue(0.0),
            move || gone.removeFromSuperview(),
        );
        if self.browser.tabs().next().is_none() {
            self.command.open(CommandMode::NewTab, &self.browser);
        }
        self.render(FADE_DURATION);
        tracing::info!("welcome closed");
    }
}

/// How the welcome reaches the browser window it shows in. Get one from
/// [`crate::mac::BrowserChrome::welcome_host`]. It does not keep the window alive.
#[derive(Clone)]
pub struct WelcomeHost {
    controller: Weak<ChromeController>,
}

impl WelcomeHost {
    pub(crate) fn new(controller: &ChromeController) -> Self {
        Self {
            controller: Weak::from(controller),
        }
    }

    fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Option<R> {
        self.controller.load()?.with_state(f)
    }

    /// Covers the window with the welcome's view. False if the window is gone.
    pub(crate) fn show(&self, view: &NSView) -> bool {
        self.with_state(|s| s.show_welcome(view)).is_some()
    }

    /// Takes the welcome out of the window.
    pub(crate) fn close(&self) {
        self.with_state(State::close_welcome);
    }

    /// The URLs of the window's Essentials, so the welcome does not suggest them.
    pub(crate) fn essential_urls(&self) -> Vec<String> {
        self.with_state(|s| {
            let browser = s.browser();
            browser
                .essentials()
                .iter()
                .filter_map(|id| browser.tab(*id).map(|t| t.url.clone()))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Adds pages, as URL and title, to the window's Essentials. Returns how many.
    pub(crate) fn add_essential_pages(&self, pages: &[(String, String)]) -> usize {
        self.with_state(|s| s.add_essential_pages(pages))
            .unwrap_or(0)
    }
}
