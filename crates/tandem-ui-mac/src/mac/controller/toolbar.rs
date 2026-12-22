//! The toolbar buttons and the address bar.

use super::*;

/// Views for one toolbar button.
pub(super) struct ToolViews {
    pub(super) root: Retained<Surface>,
    pub(super) icon: Retained<NSImageView>,
    /// Symbol shown now, so it is only swapped when it changes.
    pub(super) symbol: std::cell::Cell<&'static str>,
}

/// The address bar's views.
pub(super) struct AddressViews {
    pub(super) root: Retained<Surface>,
    pub(super) icon: Retained<NSImageView>,
    pub(super) symbol: std::cell::Cell<&'static str>,
    pub(super) text: Retained<NSTextField>,
    /// The copy button at the bar's right end.
    pub(super) copy: Retained<Surface>,
    pub(super) copy_icon: Retained<NSImageView>,
}

/// Tooltip of the address bar's copy button.
fn copy_tip() -> String {
    crate::model::command::tool_tip("Copy URL", Command::CopyUrl)
}

impl State {
    /// True while the window fills its screen, in macOS full screen or whole
    /// screen. Either way the layout leaves no room for traffic lights.
    pub(super) fn window_fullscreen(&self) -> bool {
        self.window_fills_screen() || self.window_native_fullscreen()
    }

    /// True while the window is in macOS full screen.
    pub(super) fn window_native_fullscreen(&self) -> bool {
        self.ui
            .window
            .styleMask()
            .contains(NSWindowStyleMask::FullScreen)
    }

    /// Right edge and vertical centre of the traffic lights in sidebar coordinates.
    pub(super) fn traffic_lights(&self, chrome: &ChromeLayout) -> Option<(f64, f64)> {
        // On the right, the lights sit over the page, not in the sidebar's top row.
        if !chrome.traffic_lights || self.sidebar.side() == SidebarSide::Right {
            return None;
        }
        let zoom = self
            .ui
            .window
            .standardWindowButton(NSWindowButton::ZoomButton)?;
        // SAFETY: reading the view hierarchy on the main thread.
        let parent = unsafe { zoom.superview() }?;
        // Convert through the root view, which never moves, then into the sidebar's
        // target frame. The sidebar's own view may still be sliding into place.
        let r = self
            .ui
            .root
            .convertRect_fromView(zoom.frame(), Some(&parent));
        Some((
            r.origin.x + r.size.width - chrome.sidebar.x,
            r.origin.y + r.size.height / 2.0 - chrome.sidebar.y,
        ))
    }

    /// The toolbar and address bar geometry for the current window.
    pub(super) fn sidebar_chrome(&self) -> SidebarChrome {
        self.chrome_for(&self.chrome_now())
    }

    /// A press on the toolbar or address bar.
    pub(super) fn chrome_click(&mut self, hit: ChromeHit) {
        let command = match hit {
            ChromeHit::Address => Command::EditUrl,
            ChromeHit::Copy if self.can_copy_url() => Command::CopyUrl,
            ChromeHit::Copy => Command::EditUrl,
            ChromeHit::Tool(ToolbarButton::Sidebar) => Command::ToggleCompact,
            ChromeHit::Tool(ToolbarButton::Back) => Command::Back,
            ChromeHit::Tool(ToolbarButton::Forward) => Command::Forward,
            ChromeHit::Tool(ToolbarButton::Reload) => {
                if self.browser.active_tab().is_some_and(|t| t.nav.loading) {
                    Command::Stop
                } else {
                    Command::Reload
                }
            }
        };
        self.press_chrome(hit);
        // Toolbar buttons run on the state, past the controller that counts
        // commands, so they are counted here.
        tandem_telemetry::record(tandem_telemetry::Event::CommandUsed {
            command: command.name(),
            via: tandem_telemetry::Via::Mouse,
        });
        self.perform(command);
    }

    /// Dips the button under a press, so it answers before the page does. A
    /// button with nothing to do stays still, and the address bar opens the
    /// command bar, which is answer enough.
    fn press_chrome(&self, hit: ChromeHit) {
        match hit {
            ChromeHit::Tool(button) => {
                let views = self.ui.tools.iter().find(|(b, _)| *b == button);
                if let Some((_, views)) = views.filter(|_| self.tool_enabled(button)) {
                    views.root.press();
                }
            }
            ChromeHit::Copy if self.can_copy_url() => self.ui.address.copy.press(),
            ChromeHit::Copy | ChromeHit::Address => {}
        }
    }

    /// True when a toolbar button has something to do on the active tab.
    fn tool_enabled(&self, button: ToolbarButton) -> bool {
        let tab = self.browser.active_tab();
        match button {
            ToolbarButton::Sidebar => true,
            ToolbarButton::Back => tab.is_some_and(|t| t.nav.can_go_back),
            ToolbarButton::Forward => tab.is_some_and(|t| t.nav.can_go_forward),
            ToolbarButton::Reload => tab.is_some(),
        }
    }

    /// True when the active tab has a URL to copy.
    fn can_copy_url(&self) -> bool {
        self.browser.active_tab().is_some_and(|t| !t.url.is_empty())
    }

    /// The address bar text, icon and tooltip.
    pub(super) fn update_address(&self) {
        // Address bar.
        let address = &self.ui.address;
        let active = self.browser.active_tab();
        let text = active
            .map(crate::model::Tab::address_label)
            .unwrap_or_default();
        let (shown, tint, icon) = if let Some(page) = self.cover_page() {
            let (words, icon) = page.title();
            (words.to_owned(), Color::Ink, icon)
        } else if text.is_empty() && self.kind().is_private() {
            (
                super::private_window::ADDRESS_PLACEHOLDER.to_owned(),
                Color::Ink3,
                super::private_window::SYMBOL,
            )
        } else if text.is_empty() {
            (
                "Search or enter address".to_owned(),
                Color::Ink3,
                "magnifyingglass",
            )
        } else {
            let icon = if active.is_some_and(crate::model::Tab::is_secure) {
                "lock.fill"
            } else {
                "globe"
            };
            (text, Color::Ink, icon)
        };
        set_text(&address.text, &shown);
        address.text.setTextColor(Some(&color(tint)));
        if address.symbol.replace(icon) != icon {
            address
                .icon
                .setImage(symbol(icon, text::CAPTION.size, Weight::Medium).as_deref());
        }
        let tip = active.map_or(String::new(), |t| t.url.clone());
        address.root.setToolTip(Some(&NSString::from_str(&tip)));
        address.copy.setHidden(!self.can_copy_url());
    }

    /// Hover fills, icons and enabled state of the toolbar and address bar.
    pub(super) fn update_toolbar(&self) {
        let nav = self.browser.active_tab().map(|t| t.nav).unwrap_or_default();
        for (button, views) in &self.ui.tools {
            let enabled = self.tool_enabled(*button);
            let (name, tip) = match button {
                ToolbarButton::Sidebar => {
                    let name = match self.sidebar.side() {
                        SidebarSide::Left => "sidebar.left",
                        SidebarSide::Right => "sidebar.right",
                        SidebarSide::Top => "rectangle.topthird.inset.filled",
                    };
                    (name, "Toggle sidebar  \u{2318}S")
                }
                ToolbarButton::Back => ("chevron.left", "Back  \u{2318}["),
                ToolbarButton::Forward => ("chevron.right", "Forward  \u{2318}]"),
                ToolbarButton::Reload if nav.loading => ("xmark", "Stop  \u{2318}."),
                ToolbarButton::Reload => ("arrow.clockwise", "Reload  \u{2318}R"),
            };
            if views.symbol.replace(name) != name {
                views
                    .icon
                    .setImage(symbol(name, text::BODY.size, Weight::Medium).as_deref());
                views.root.setToolTip(Some(&NSString::from_str(tip)));
            }
            let hovered = self.chrome_hover == Some(ChromeHit::Tool(*button));
            views.root.set_fill(Fill::Tool {
                hovered: hovered && enabled,
            });
            let tint = if enabled { Color::Ink2 } else { Color::Ink3 };
            views.icon.setContentTintColor(Some(&color(tint)));
        }
        // Over the copy button only the button lights up, so it reads as its own target.
        let on_copy = self.chrome_hover == Some(ChromeHit::Copy) && self.can_copy_url();
        self.ui.address.root.set_fill(Fill::Address {
            hovered: self.chrome_hover == Some(ChromeHit::Address),
        });
        self.ui
            .address
            .copy
            .set_fill(Fill::Tool { hovered: on_copy });
        let tint = if on_copy { Color::Ink } else { Color::Ink3 };
        self.ui
            .address
            .copy_icon
            .setContentTintColor(Some(&color(tint)));
    }

    /// Frames of the toolbar buttons and the address bar.
    pub(super) fn apply_toolbar_frames(&self, top: &SidebarChrome) {
        let ui = &self.ui;
        // Toolbar and address bar.
        for (button, views) in &ui.tools {
            match top.tool(*button) {
                Some(rect) => {
                    views.root.setHidden(false);
                    views.root.setFrame(ns_rect(rect));
                    views
                        .icon
                        .setFrame(ns_rect(Rect::new(0.0, 0.0, rect.width, rect.height)));
                }
                None => views.root.setHidden(true),
            }
        }
        let a = top.address;
        ui.address.root.setFrame(ns_rect(a));
        let icon = text::CAPTION.line;
        ui.address.icon.setFrame(ns_rect(Rect::new(
            space::S12,
            (a.height - icon) / 2.0,
            icon,
            icon,
        )));
        let c = top.copy;
        ui.address
            .copy
            .setFrame(ns_rect(Rect::new(c.x - a.x, c.y - a.y, c.width, c.height)));
        ui.address
            .copy_icon
            .setFrame(ns_rect(Rect::new(0.0, 0.0, c.width, c.height)));
        let text_x = space::S12 + icon + space::S8;
        let text_end = c.x - a.x - space::S4;
        place_label(&ui.address.text, text_x, text_end - text_x, a.height);
    }
}

/// The toolbar buttons, in [`ToolbarButton::ALL`] order.
pub(super) fn build_tools(
    mtm: MainThreadMarker,
    parent: &NSView,
) -> Vec<(ToolbarButton, ToolViews)> {
    ToolbarButton::ALL
        .iter()
        .map(|button| {
            let root = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
            let icon = symbol_view(mtm, "", text::BODY.size, Weight::Medium, Color::Ink2);
            root.addSubview(&icon);
            parent.addSubview(&root);
            (
                *button,
                ToolViews {
                    root,
                    icon,
                    symbol: std::cell::Cell::new(""),
                },
            )
        })
        .collect()
}

/// The address bar: a rounded field that opens the command bar on the current URL.
pub(super) fn build_address(mtm: MainThreadMarker, parent: &NSView) -> AddressViews {
    let root = Surface::new(mtm, Fill::Address { hovered: false }, ADDRESS_RADIUS);
    let icon = symbol_view(mtm, "", text::CAPTION.size, Weight::Medium, Color::Ink3);
    root.addSubview(&icon);
    let text = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
    root.addSubview(&text);
    let copy = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    let copy_icon = symbol_view(
        mtm,
        "doc.on.doc",
        text::CAPTION.size,
        Weight::Medium,
        Color::Ink3,
    );
    copy.addSubview(&copy_icon);
    copy.setToolTip(Some(&NSString::from_str(&copy_tip())));
    copy.setHidden(true);
    root.addSubview(&copy);
    parent.addSubview(&root);
    AddressViews {
        root,
        icon,
        symbol: std::cell::Cell::new(""),
        text,
        copy,
        copy_icon,
    }
}
