//! Web panels: small web pages docked beside the page, which stay loaded while
//! the human browses. The model is [`crate::model::web_panel`]. See ADR 0049.
//!
//! - `views`: the panel's card and grip, and the bar of icons that opens panels.
//! - `input`: the pointer on the header, the grip and the bar.
//!
//! The panel list comes from the settings, through the window coordinator. A change
//! made here, such as a new panel or a new width, goes back the same way, so every
//! window and the settings file agree. Each window loads its own page for a panel
//! the first time it opens there, in the Default profile. The window's
//! [`crate::model::PageViews`] holds those pages, so they are counted with the rest.
//! Agents never see them: they are not tabs, and the broker never hears of them.
//! Private windows have no panels.

mod input;
mod views;

use std::cell::Cell;

use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_settings::{PanelMode, PanelSettings};

use super::{ChromeController, ROWS_DURATION, State, fill_mask};
use crate::mac::style::{FADE_DURATION, animate, reduce_motion};
use crate::mac::windows::WindowRequest;
use crate::model::layout::{ChromeLayout, PanelSide};
use crate::model::side_page::{PageReport, header_title};
use crate::model::tab_menu::TabAction;
use crate::model::web_panel::layout::{PanelPart, PanelPlace, grip, header, place, side_for};
use crate::model::web_panel::menu::can_be_panel;
use crate::model::web_panel::{PanelId, PanelSync, WebPanels};

pub(super) use self::input::Hover;

/// The window's web panels: the model, the card, the icon bar, and what the
/// pointer is doing to them.
pub(super) struct Panels {
    pub(super) model: WebPanels,
    card: views::Card,
    bar: views::Bar,
    /// Where the open panel went at the last layout.
    placed: Cell<Option<PanelPlace>>,
    /// The page view in the card now.
    mounted: Option<TabId>,
    /// What the pointer is over on the header or the bar.
    hover: Cell<Option<Hover>>,
    /// A width drag in progress: the panel's frame when it began.
    resize: Cell<Option<crate::model::layout::Rect>>,
    /// True while the header shows over the page's top.
    header_shown: Cell<bool>,
}

impl Panels {
    /// Builds the hidden card in `root`, under the sidebar, and the empty bar on
    /// the sidebar's paper.
    pub(super) fn new(
        mtm: objc2::MainThreadMarker,
        controller: &ChromeController,
        root: &NSView,
        sidebar_host: &NSView,
        sidebar_bg: &NSView,
    ) -> Self {
        Self {
            model: WebPanels::default(),
            card: views::Card::new(mtm, controller, root, sidebar_host),
            bar: views::Bar::new(mtm, controller, sidebar_bg),
            placed: Cell::new(None),
            mounted: None,
            hover: Cell::new(None),
            resize: Cell::new(None),
            header_shown: Cell::new(false),
        }
    }
}

impl State {
    /// True when this window shows panels: the human turned them on, and the
    /// window is not private.
    pub(super) fn has_panels(&self) -> bool {
        !self.kind().is_private() && self.panels.model.enabled()
    }

    /// The side of the page the panel takes: across from the sidebar.
    fn panel_side(&self) -> PanelSide {
        side_for(self.sidebar.side())
    }

    /// `chrome` with the open web panel placed, then the agent panel docked on
    /// the other side.
    pub(super) fn docked(&self, chrome: ChromeLayout) -> ChromeLayout {
        let open = self
            .panels
            .model
            .open()
            .filter(|_| self.has_panels() && !self.cover_open())
            .map(|p| (f64::from(p.width), self.panels.model.mode()));
        // The agent panel takes the window's edge first, so a web panel docks
        // between it and the page, and a floating one never covers it.
        let placed = place(self.dock_agent(chrome), open, self.panel_side());
        self.panels.placed.set(placed.panel);
        placed.chrome
    }

    /// The open panel as the pointer sees it, while its card shows.
    pub(super) fn panel_layer(&self, root: &NSView) -> Option<crate::model::pointer::PanelLayer> {
        let card = &self.panels.card;
        if card.host.isHidden() {
            return None;
        }
        let rect = |v: &NSView| {
            let r = v.convertRect_toView(v.bounds(), Some(root));
            crate::model::layout::Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
        };
        Some(crate::model::pointer::PanelLayer {
            tab: self.panels.mounted,
            card: rect(&card.host),
            grip: rect(&card.grip),
            header: self.panels.header_shown.get(),
        })
    }

    /// Takes the panel list from the settings: at launch, after another window
    /// changed it, or after the settings page did.
    pub(crate) fn set_web_panels(&mut self, settings: PanelSettings) {
        if self.kind().is_private() {
            return;
        }
        let sync = self.panels.model.set_settings(settings);
        self.apply_panel_sync(sync);
        self.command.set_web_panels(self.panels.model.enabled());
        self.render(ROWS_DURATION);
    }

    /// The panel list as this window holds it, for the coordinator to save.
    pub(crate) fn web_panels(&self) -> PanelSettings {
        self.panels.model.settings().clone()
    }

    /// Drops pages whose panel went away and switches user agents that changed.
    fn apply_panel_sync(&mut self, sync: PanelSync) {
        for tab in sync.dropped {
            self.drop_panel_page(tab);
        }
        for (tab, mobile) in sync.mobile {
            self.content.set_mobile(tab, mobile);
        }
    }

    /// Tells the coordinator when this window changed the list, so the settings and
    /// the other windows follow.
    fn panels_edited(&mut self, sync: PanelSync) {
        self.apply_panel_sync(sync);
        if self.panels.model.take_changed() {
            self.request(WindowRequest::PanelsChanged);
        }
    }

    /// Makes the active tab's page a web panel and opens it.
    pub(super) fn add_panel_from_active(&mut self) {
        if let Some(tab) = self.browser.active_tab().map(|t| t.id) {
            self.add_panel_from(tab);
        }
    }

    /// Makes `tab`'s page a web panel and opens it. Agent tabs and pages that are
    /// not on the web cannot be panels.
    pub(super) fn add_panel_from(&mut self, tab: TabId) {
        let Some(tab) = self.browser.tab(tab) else {
            return;
        };
        if !self.has_panels() || tab.agent.is_some() || !can_be_panel(&tab.url) {
            return;
        }
        let (url, title) = (tab.url.clone(), tab.display_title());
        let (added, sync) = self.panels.model.add(&url, &title);
        tracing::info!(panel = ?added, "web panel added");
        self.panels_edited(sync);
        self.render(ROWS_DURATION);
    }

    /// Opens panel `id`, or closes it when it is open.
    pub(super) fn toggle_panel(&mut self, id: PanelId) {
        self.panels.model.toggle(id);
        if self.panels.model.open_id() == Some(id) {
            crate::mac::usage::feature(self.mtm, tandem_telemetry::Feature::WebPanelOpened);
        }
        self.render(ROWS_DURATION);
    }

    /// Closes the open panel, or opens the one shown last.
    pub(super) fn toggle_any_panel(&mut self) {
        if self.has_panels() {
            self.panels.model.toggle_any();
            self.render(ROWS_DURATION);
        }
    }

    /// Floats open panels over the page, or docks them beside it.
    fn toggle_panel_mode(&mut self) {
        let sync = self.panels.model.edit(|s| {
            s.mode = match s.mode {
                PanelMode::Docked => PanelMode::Floating,
                PanelMode::Floating => PanelMode::Docked,
            };
        });
        self.panels_edited(sync);
    }

    /// Does an action from a panel icon's menu. The caller renders.
    pub(super) fn panel_action(&mut self, id: PanelId, action: TabAction) {
        tracing::info!(panel = id, ?action, "web panel action");
        let page = self.panels.model.page(id).map(|t| t.id);
        match action {
            TabAction::PanelReload => {
                if let Some(tab) = page {
                    self.content
                        .page_command(tab, crate::model::Command::Reload);
                }
            }
            TabAction::PanelMobile => {
                let sync = self.panels.model.edit(|s| {
                    if let Some(p) = s.get_mut(id) {
                        p.mobile = !p.mobile;
                    }
                });
                self.panels_edited(sync);
            }
            TabAction::PanelMute => {
                if let Some((tab, muted)) = self.panels.model.toggle_muted(id) {
                    self.content.set_muted(tab, muted);
                }
            }
            TabAction::PanelMode => self.toggle_panel_mode(),
            TabAction::PanelOpenTab => {
                let url = page
                    .and_then(|_| self.panels.model.page(id))
                    .map(|t| t.url.clone())
                    .or_else(|| self.panels.model.get(id).map(|p| p.url.clone()));
                if let Some(url) = url {
                    self.open_tab(&url);
                }
            }
            TabAction::PanelUnload => {
                if let Some(tab) = self.panels.model.unload(id) {
                    self.drop_panel_page(tab);
                }
            }
            TabAction::PanelRemove => {
                let sync = self.panels.model.edit(|s| {
                    s.remove(id);
                });
                self.panels_edited(sync);
            }
            _ => {}
        }
    }

    /// A press on a header button.
    fn panel_part(&mut self, part: PanelPart) {
        let Some(tab) = self.panels.model.open_page().map(|t| (t.id, t.nav)) else {
            if part == PanelPart::Close {
                self.close_panel();
            }
            return;
        };
        let (tab, nav) = tab;
        let command = match part {
            PanelPart::Back => crate::model::Command::Back,
            PanelPart::Forward => crate::model::Command::Forward,
            PanelPart::Reload if nav.loading => crate::model::Command::Stop,
            PanelPart::Reload => crate::model::Command::Reload,
            PanelPart::Mode => {
                self.toggle_panel_mode();
                self.render(ROWS_DURATION);
                return;
            }
            PanelPart::Close => {
                self.close_panel();
                return;
            }
        };
        self.content.page_command(tab, command);
    }

    /// Closes the open panel and gives focus back to the page. Its page stays.
    fn close_panel(&mut self) {
        if self.panels.model.close() {
            if let Some(active) = self.browser.active_tab().map(|t| t.id) {
                self.content.focus_page(active);
            }
            self.render(ROWS_DURATION);
        }
    }

    /// True when `tab` is one of this window's panel pages.
    pub(crate) fn holds_panel(&self, tab: TabId) -> bool {
        self.panels.model.holds(tab)
    }

    /// Every panel page this window holds, for the page view leak check.
    pub(super) fn panel_tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.panels.model.tabs()
    }

    /// Takes a page report for a panel's page. Returns false if `tab` is not one.
    pub(super) fn panel_report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        if !self.panels.model.holds(tab) {
            return false;
        }
        let favicon = matches!(report, PageReport::Favicon(_));
        if self.panels.model.report(tab, report) {
            self.update_panel_header();
        }
        if favicon {
            self.update_panel_bar();
        }
        true
    }

    /// Mounts the open panel's page in the card and frames the card, or hides
    /// it when no panel is open. Part of the render pass, after the layout.
    pub(super) fn sync_web_panel(&mut self) {
        let placed = self.panels.placed.get();
        let open = placed.and(self.panels.model.open_id());
        let Some((id, place)) = open.zip(placed) else {
            self.unmount_panel();
            self.panels.card.set_hidden(true);
            if self.panels.header_shown.replace(false) {
                self.panels.card.show_header(false);
            }
            return;
        };
        let Some((tab, made)) = self.panels.model.page_for(id).map(|(t, m)| (t.clone(), m)) else {
            return;
        };
        // Frame the card first, so a new page view starts at its final size.
        let head = header(place.frame.width);
        self.panels.card.layout(
            place.frame,
            place.floating,
            grip(place.frame, self.panel_side()),
            &head,
        );
        if self.panels.mounted != Some(tab.id) {
            self.unmount_panel();
            let mobile = self.panels.model.get(id).is_some_and(|p| p.mobile);
            let mtm = self.mtm;
            let content = &mut self.content;
            let view = self
                .tab_views
                .panel_view(tab.id, || content.view_for_panel(&tab, mobile, mtm));
            view.setFrame(self.panels.card.page.bounds());
            view.setAutoresizingMask(fill_mask());
            self.panels.card.page.addSubview(&view);
            self.panels.mounted = Some(tab.id);
            self.content.tab_shown(tab.id);
            tracing::debug!(panel = id, %tab.id, made, "web panel shown");
        }
        self.update_panel_header();
        let card = &self.panels.card;
        if card.host.isHidden() {
            card.set_hidden(false);
            if !reduce_motion() {
                let host = card.host.clone();
                host.setAlphaValue(0.0);
                animate(FADE_DURATION, || host.setAlphaValue(1.0));
            }
        }
    }

    /// Takes the shown panel page out of the card. Its page keeps running,
    /// throttled, so a chat keeps its place and music keeps playing.
    fn unmount_panel(&mut self) {
        let Some(tab) = self.panels.mounted.take() else {
            return;
        };
        if let Some(view) = self.tab_views.panel(tab) {
            view.removeFromSuperview();
        }
        self.content.tab_hidden(tab);
    }

    /// Lets go of a panel page and tells the content source, which closes it.
    fn drop_panel_page(&mut self, tab: TabId) {
        if self.panels.mounted == Some(tab) {
            self.unmount_panel();
        }
        if let Some(view) = self.tab_views.release_panel(tab) {
            view.removeFromSuperview();
        }
        self.content.tab_closed(tab);
    }

    /// Drops every panel page without a render, as the window closes.
    pub(super) fn drop_web_panels(&mut self) {
        for tab in self.panels.model.unload_all() {
            self.drop_panel_page(tab);
        }
    }

    /// The header's site, title and buttons, for the open panel.
    fn update_panel_header(&self) {
        let card = &self.panels.card;
        let page = self.panels.model.open_page();
        let (site, title) = page.map_or((String::new(), String::new()), |t| {
            (t.host(), header_title(t))
        });
        card.set_header(&site, &title);
        let nav = page.map(|t| t.nav).unwrap_or_default();
        let hover = self.panels.hover.get();
        let lit = |part: PanelPart| hover == Some(Hover::Part(part));
        let float = self.panels.model.mode() == PanelMode::Docked;
        let side = self.panel_side();
        for (part, button) in &card.buttons {
            let (name, tip, enabled) = match part {
                PanelPart::Back => ("chevron.left", "Back", nav.can_go_back),
                PanelPart::Forward => ("chevron.right", "Forward", nav.can_go_forward),
                PanelPart::Reload if nav.loading => ("xmark", "Stop", true),
                PanelPart::Reload => ("arrow.clockwise", "Reload", page.is_some()),
                PanelPart::Mode if float => ("square.on.square", "Float over the page", true),
                PanelPart::Mode => match side {
                    PanelSide::Left => ("sidebar.left", "Dock beside the page", true),
                    PanelSide::Right => ("sidebar.right", "Dock beside the page", true),
                },
                PanelPart::Close => ("xmark", "Close panel  \u{2325}\u{2318}P", true),
            };
            button.show(name, tip, lit(*part), enabled);
        }
    }
}
