//! The controller: owns the model and the views, and keeps them in step.
//!
//! Every change goes the same way. An event or command updates the model, then
//! [`State::render`] makes the views match it. Rendering is idempotent: it
//! creates missing views, removes stale ones, then sets every frame inside one
//! Core Animation group. Animations fall out of that: a frame that changed
//! slides, one that did not stays put.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSControl,
    NSControlTextEditingDelegate, NSFocusRingType, NSFont, NSImage, NSImageView, NSMenuItem,
    NSTextField, NSTextFieldDelegate, NSTextView, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowButton,
    NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNotification, NSObject, NSPoint, NSRect, NSSize, NSString};
use tandem_core::TabId;

use super::content::ContentSource;
use super::style::{
    self, COMPACT_DURATION, FADE_DURATION, PEEK_DURATION, ROWS_DURATION, SPACE_DURATION, Weight,
    animate, center_text, label, ns_rect, place_label, set_text,
};
use super::views::{EventView, Fill, Handler, Pointer, ScrollPhase, Source, Surface, ViewEvent};
use crate::model::command::MAX_ITEMS;
use crate::model::layout::{
    self, BOTTOM_BAR_HEIGHT, COMMAND_INPUT_HEIGHT, COMMAND_LIST_PAD, COMMAND_ROW_HEIGHT,
    ChromeLayout, Rect, SidebarHit, SidebarItem,
};
use crate::model::{
    Browser, Command, CommandBar, CommandMode, CommandOutcome, Section, Sidebar, SpaceId,
};

/// Pointer travel before a press on a tab becomes a drag, in points.
const DRAG_SLOP: f64 = 4.0;
/// Fraction of the sidebar width a swipe must travel to switch spaces.
const SWIPE_FRACTION: f64 = 0.22;
/// How much a swipe past the first or last space moves, as a fraction of the finger travel.
const RUBBER_BAND: f64 = 0.25;
/// Corner radius of the command bar.
const COMMAND_RADIUS: f64 = 14.0;

/// Views for one row or tile in the sidebar.
struct RowViews {
    root: Retained<Surface>,
    letter: Retained<NSTextField>,
    title: Option<Retained<NSTextField>>,
    close: Option<Retained<NSTextField>>,
}

/// Views for one space's page in the sidebar.
struct PageViews {
    view: Retained<Surface>,
    header: Retained<NSTextField>,
    rows: HashMap<SidebarItem, RowViews>,
}

/// Views for one command bar result.
struct ResultViews {
    root: Retained<Surface>,
    title: Retained<NSTextField>,
    subtitle: Retained<NSTextField>,
    hint: Retained<NSTextField>,
}

/// The command bar's views.
struct CommandViews {
    scrim: Retained<EventView>,
    host: Retained<Surface>,
    panel: Retained<NSVisualEffectView>,
    body: Retained<Surface>,
    icon: Option<Retained<NSImageView>>,
    field: Retained<NSTextField>,
    separator: Retained<Surface>,
    results: Retained<EventView>,
    rows: Vec<ResultViews>,
    shown: bool,
}

/// Every view the chrome owns.
struct Ui {
    window: Retained<NSWindow>,
    root: Retained<EventView>,
    backdrop: Retained<NSVisualEffectView>,
    card: Retained<Surface>,
    clip: Retained<Surface>,
    empty: Retained<NSTextField>,
    sidebar_host: Retained<Surface>,
    sidebar_fx: Retained<NSVisualEffectView>,
    sidebar: Retained<EventView>,
    pages_clip: Retained<Surface>,
    pages: HashMap<SpaceId, PageViews>,
    dots: Vec<Retained<Surface>>,
    command: CommandViews,
    mounted: Option<(TabId, Retained<NSView>)>,
}

/// A press on a tab that may become a drag.
#[derive(Debug, Clone, Copy)]
struct Drag {
    item: SidebarItem,
    start: (f64, f64),
    grab: (f64, f64),
    active: bool,
}

/// Model plus views. Lives in the controller's `RefCell`.
pub(crate) struct State {
    mtm: MainThreadMarker,
    browser: Browser,
    sidebar: Sidebar,
    command: CommandBar,
    content: Box<dyn ContentSource>,
    tab_views: HashMap<TabId, Retained<NSView>>,
    hover: Option<SidebarHit>,
    drag: Option<Drag>,
    swipe: Option<f64>,
    shown_space: usize,
    quit_on_close: bool,
    ui: Ui,
}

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
                self.perform(command);
            }
        }
    }

    unsafe impl NSObjectProtocol for ChromeController {}

    unsafe impl NSControlTextEditingDelegate for ChromeController {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            self.with_state(|s| {
                let query = s.ui.command.field.stringValue().to_string();
                s.command.set_query(query, &s.browser);
                s.render(0.0);
            });
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, selector: Sel) -> bool {
            self.with_state(|s| s.command_key(selector)).unwrap_or(false)
        }
    }

    unsafe impl NSTextFieldDelegate for ChromeController {}

    unsafe impl NSWindowDelegate for ChromeController {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            let quit = self.with_state(|s| s.quit_on_close).unwrap_or(false);
            if quit {
                let mtm = self.mtm();
                NSApplication::sharedApplication(mtm).terminate(None);
            }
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
        let ui = build_ui(mtm, &this);
        let shown_space = browser.active_space_index();
        *this.ivars().state.borrow_mut() = Some(State {
            mtm,
            browser,
            sidebar: Sidebar::default(),
            command: CommandBar::default(),
            content,
            tab_views: HashMap::new(),
            hover: None,
            drag: None,
            swipe: None,
            shown_space,
            quit_on_close: false,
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

    /// Applies a command, as a menu item or shortcut would.
    pub(crate) fn perform(&self, command: Command) {
        self.with_state(|s| s.perform(command));
    }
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

    /// Sets a tab's title, as the page reports it.
    pub(crate) fn set_tab_title(&mut self, tab: TabId, title: &str) {
        if self.browser.set_title(tab, title).is_ok() {
            self.render(0.0);
        }
    }

    /// Sets a tab's URL, as the page reports it after a link or redirect.
    pub(crate) fn set_tab_url(&mut self, tab: TabId, url: &str) {
        if self.browser.set_url(tab, url).is_ok() {
            self.render(0.0);
        }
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

    /// Replaces the command bar's input, as if typed.
    pub(crate) fn set_command_query(&mut self, query: &str) {
        if self.command.is_open() {
            self.ui
                .command
                .field
                .setStringValue(&NSString::from_str(query));
            self.command.set_query(query, &self.browser);
            self.render(0.0);
        }
    }

    pub(crate) fn perform(&mut self, command: Command) {
        tracing::debug!(?command, "chrome command");
        let active = self.browser.active_tab().map(|t| t.id);
        let duration = match command {
            Command::NewTab => {
                self.command.open(CommandMode::NewTab, &self.browser);
                0.0
            }
            Command::EditUrl => {
                let mode = active.map_or(CommandMode::NewTab, CommandMode::EditUrl);
                self.command.open(mode, &self.browser);
                0.0
            }
            Command::CloseTab => {
                if let Some(tab) = active {
                    self.close_tab(tab);
                }
                ROWS_DURATION
            }
            Command::ReopenClosedTab => {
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
            Command::TogglePin => {
                if let Some(tab) = active {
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
            Command::Back | Command::Forward | Command::Reload => {
                if let Some(tab) = active {
                    self.content.page_command(tab, command);
                }
                return;
            }
        };
        self.render(duration);
    }

    fn close_tab(&mut self, tab: TabId) {
        if self.browser.close(tab).is_ok() {
            self.tab_views.remove(&tab);
            self.content.tab_closed(tab);
            if self.hover == Some(SidebarHit::Close(tab)) {
                self.hover = None;
            }
        }
    }

    fn apply_outcome(&mut self, outcome: CommandOutcome) {
        match outcome {
            CommandOutcome::SwitchTab(tab) => {
                let _ = self.browser.activate(tab);
            }
            CommandOutcome::OpenNewTab(url) => {
                self.browser.record_typed(url.clone());
                self.browser.open_tab(url, "");
            }
            CommandOutcome::Navigate { tab, url } => {
                if self.browser.navigate(tab, url).is_ok()
                    && let Some(t) = self.browser.tab(tab)
                {
                    self.content.navigate(t);
                }
            }
        }
    }

    /// Arrow keys, Return and Escape inside the command bar's text field.
    fn command_key(&mut self, selector: Sel) -> bool {
        if selector == sel!(moveUp:) {
            self.command.move_selection(-1);
        } else if selector == sel!(moveDown:) || selector == sel!(insertTab:) {
            self.command.move_selection(1);
        } else if selector == sel!(insertNewline:) {
            if let Some(outcome) = self.command.choose() {
                self.apply_outcome(outcome);
            }
            self.render(ROWS_DURATION);
            return true;
        } else if selector == sel!(cancelOperation:) {
            self.command.close();
        } else {
            return false;
        }
        self.render(0.0);
        true
    }

    /// Routes an event from one of the chrome's event views.
    fn handle(&mut self, source: Source, event: ViewEvent) -> bool {
        match (source, event) {
            (Source::Root, ViewEvent::Resized) => {
                self.render(0.0);
                true
            }
            (Source::Root, ViewEvent::Pointer { kind, x, .. }) => {
                let changed = match kind {
                    Pointer::Moved => self.sidebar.pointer_moved(x),
                    Pointer::Exited => self.sidebar.pointer_left_window(x),
                    _ => return false,
                };
                if changed {
                    self.render(PEEK_DURATION);
                }
                true
            }
            (Source::Sidebar, ViewEvent::Pointer { kind, x, y }) => {
                self.sidebar_pointer(kind, x, y)
            }
            (Source::Sidebar, ViewEvent::Scroll { dx, dy, phase }) => {
                self.sidebar_swipe(dx, dy, phase)
            }
            (Source::Results, ViewEvent::Pointer { kind, y, .. }) => {
                let row = ((y - COMMAND_LIST_PAD) / COMMAND_ROW_HEIGHT).floor();
                if row >= 0.0 {
                    // Bounded by the check above and the result count below.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    self.command.select(row as usize);
                }
                if kind == Pointer::Down
                    && let Some(outcome) = self.command.choose()
                {
                    self.apply_outcome(outcome);
                    self.render(ROWS_DURATION);
                } else {
                    self.render(0.0);
                }
                true
            }
            (
                Source::Scrim,
                ViewEvent::Pointer {
                    kind: Pointer::Down,
                    ..
                },
            ) => {
                self.command.close();
                self.render(0.0);
                true
            }
            _ => false,
        }
    }

    fn sidebar_size(&self) -> (f64, f64) {
        let size = self.ui.sidebar.bounds().size;
        (size.width, size.height)
    }

    fn sidebar_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let (width, height) = self.sidebar_size();
        let layout = layout::layout_space(self.browser.active_space(), width);
        match kind {
            Pointer::Moved => {
                let hit = if y < height - BOTTOM_BAR_HEIGHT {
                    layout.hit(x, y)
                } else {
                    None
                };
                if hit != self.hover {
                    self.hover = hit;
                    self.update_fills();
                }
                true
            }
            Pointer::Exited => {
                if self.hover.take().is_some() {
                    self.update_fills();
                }
                true
            }
            Pointer::Down => {
                if y >= height - BOTTOM_BAR_HEIGHT {
                    let dots = layout::space_dots(width, height, self.browser.spaces().len());
                    return match dots.iter().position(|r| r.contains(x, y)) {
                        Some(i) => {
                            self.browser.switch_space(i);
                            self.render(SPACE_DURATION);
                            true
                        }
                        None => false,
                    };
                }
                match layout.hit(x, y) {
                    Some(SidebarHit::Close(tab)) => {
                        self.close_tab(tab);
                        self.render(ROWS_DURATION);
                        true
                    }
                    Some(SidebarHit::Item(SidebarItem::NewTab)) => {
                        self.command.open(CommandMode::NewTab, &self.browser);
                        self.render(0.0);
                        true
                    }
                    Some(SidebarHit::Item(item)) => {
                        if let (Some(tab), Some(rect)) = (item.tab(), layout.rect_of(item)) {
                            let _ = self.browser.activate(tab);
                            self.drag = Some(Drag {
                                item,
                                start: (x, y),
                                grab: (x - rect.x, y - rect.y),
                                active: false,
                            });
                            self.render(0.0);
                        }
                        true
                    }
                    None => false,
                }
            }
            Pointer::Dragged => {
                let Some(mut drag) = self.drag else {
                    return false;
                };
                let (dx, dy) = (x - drag.start.0, y - drag.start.1);
                if !drag.active && dx.hypot(dy) >= DRAG_SLOP {
                    drag.active = true;
                    // Lift the dragged row above its neighbours.
                    if let Some(row) = self.active_row(drag.item) {
                        let page = self.active_page_view();
                        row.root.removeFromSuperview();
                        if let Some(page) = page {
                            page.addSubview(&row.root);
                        }
                    }
                }
                self.drag = Some(drag);
                if !drag.active {
                    return true;
                }
                let Some(section) = drag.item.section() else {
                    return true;
                };
                if let (Some(rect), Some(tab)) = (layout.rect_of(drag.item), drag.item.tab()) {
                    let rx = if section == Section::Tabs {
                        rect.x
                    } else {
                        x - drag.grab.0
                    };
                    let frame = Rect::new(rx, y - drag.grab.1, rect.width, rect.height);
                    if let Some(row) = self.active_row(drag.item) {
                        row.root.setFrame(ns_rect(frame));
                    }
                    let current = self.browser.active_space().position(tab).map(|p| p.1);
                    let target = layout.drop_index(section, x, y);
                    if target.is_some() && target != current {
                        let _ = self.browser.move_tab(tab, target.unwrap_or(0));
                        self.render(ROWS_DURATION);
                    }
                }
                true
            }
            Pointer::Up => {
                if self.drag.take().is_some_and(|d| d.active) {
                    self.render(ROWS_DURATION);
                }
                true
            }
        }
    }

    fn sidebar_swipe(&mut self, dx: f64, dy: f64, phase: ScrollPhase) -> bool {
        match phase {
            ScrollPhase::Began => {
                self.swipe = Some(0.0);
                true
            }
            ScrollPhase::Changed => {
                let Some(total) = self.swipe else {
                    return false;
                };
                if total == 0.0 && dy.abs() > dx.abs() {
                    // Vertical scroll, not a space swipe.
                    self.swipe = None;
                    return false;
                }
                self.swipe = Some(total + dx);
                self.render(0.0);
                true
            }
            ScrollPhase::Ended | ScrollPhase::Cancelled => {
                let Some(total) = self.swipe.take() else {
                    return false;
                };
                let threshold = (self.sidebar.width() * SWIPE_FRACTION).max(40.0);
                if phase == ScrollPhase::Ended {
                    if total <= -threshold {
                        self.browser.cycle_space(true);
                    } else if total >= threshold {
                        self.browser.cycle_space(false);
                    }
                }
                self.render(SPACE_DURATION);
                true
            }
            ScrollPhase::Other => false,
        }
    }

    /// The swipe offset to draw, with resistance past the first and last space.
    fn swipe_offset(&self) -> f64 {
        let Some(total) = self.swipe else { return 0.0 };
        let index = self.browser.active_space_index();
        let last = self.browser.spaces().len() - 1;
        if (index == 0 && total > 0.0) || (index == last && total < 0.0) {
            total * RUBBER_BAND
        } else {
            total
        }
    }

    fn active_page_view(&self) -> Option<Retained<Surface>> {
        let id = self.browser.active_space().id();
        self.ui.pages.get(&id).map(|p| p.view.clone())
    }

    fn active_row(&self, item: SidebarItem) -> Option<&RowViews> {
        let id = self.browser.active_space().id();
        self.ui.pages.get(&id)?.rows.get(&item)
    }

    /// Makes the views match the model. Frame changes animate over `duration`.
    pub(crate) fn render(&mut self, duration: f64) {
        tracing::trace!(
            space = self.browser.active_space_index(),
            duration,
            "render"
        );
        let reduce = style::reduce_motion();
        let space_changed = self.shown_space != self.browser.active_space_index();
        let duration = match (reduce, space_changed) {
            (true, _) => 0.0,
            (false, true) => duration.max(SPACE_DURATION),
            (false, false) => duration,
        };

        let bounds = self.ui.root.bounds().size;
        let chrome = layout::chrome_layout(bounds.width, bounds.height, &self.sidebar);

        // Create and remove views with no animation, so new rows appear in place.
        self.sync_pages(&chrome);
        self.mount_active_tab();
        self.update_texts();
        self.update_fills();

        animate(duration, || self.apply_frames(&chrome));
        if reduce && space_changed {
            // Reduce Motion: no slide. Fade the new space in instead.
            if let Some(page) = self.active_page_view() {
                page.setAlphaValue(0.0);
                animate(FADE_DURATION, || page.setAlphaValue(1.0));
            }
        }
        self.shown_space = self.browser.active_space_index();

        for button in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(b) = self.ui.window.standardWindowButton(button) {
                b.setHidden(!chrome.traffic_lights);
            }
        }
        self.sync_command(&chrome);
    }

    fn sync_pages(&mut self, chrome: &ChromeLayout) {
        let mtm = self.mtm;
        let width = chrome.sidebar.width;
        let spaces = self.browser.spaces();

        // Pages.
        self.ui.pages.retain(|id, page| {
            let keep = spaces.iter().any(|s| s.id() == *id);
            if !keep {
                page.view.removeFromSuperview();
            }
            keep
        });
        for space in spaces {
            let page = self.ui.pages.entry(space.id()).or_insert_with(|| {
                let view = Surface::new(mtm, Fill::Clear, 0.0);
                let header = label(
                    mtm,
                    space.name(),
                    12.0,
                    Weight::Semibold,
                    &NSColor::secondaryLabelColor(),
                );
                view.addSubview(&header);
                self.ui.pages_clip.addSubview(&view);
                PageViews {
                    view,
                    header,
                    rows: HashMap::new(),
                }
            });
            set_text(&page.header, space.name());

            let layout = layout::layout_space(space, width);
            page.rows.retain(|item, row| {
                let keep = layout.items.iter().any(|(i, _)| i == item);
                if !keep {
                    row.root.removeFromSuperview();
                }
                keep
            });
            for (item, rect) in &layout.items {
                if !page.rows.contains_key(item) {
                    let row = build_row(mtm, *item, *rect);
                    row.root.setFrame(ns_rect(*rect));
                    page.view.addSubview(&row.root);
                    page.rows.insert(*item, row);
                }
            }
        }

        // Space dots.
        let count = spaces.len();
        while self.ui.dots.len() > count {
            if let Some(dot) = self.ui.dots.pop() {
                dot.removeFromSuperview();
            }
        }
        while self.ui.dots.len() < count {
            let dot = Surface::new(mtm, Fill::Dot { active: false }, 3.5);
            self.ui.sidebar.addSubview(&dot);
            self.ui.dots.push(dot);
        }
    }

    fn mount_active_tab(&mut self) {
        let active = self.browser.active_tab().cloned();
        let want = active.as_ref().map(|t| t.id);
        if self.ui.mounted.as_ref().map(|m| m.0) == want {
            return;
        }
        if let Some((_, view)) = self.ui.mounted.take() {
            view.removeFromSuperview();
        }
        self.ui.empty.setHidden(active.is_some());
        let Some(tab) = active else { return };
        let mtm = self.mtm;
        let content = &mut self.content;
        let view = self
            .tab_views
            .entry(tab.id)
            .or_insert_with(|| content.view_for_tab(&tab, mtm))
            .clone();
        view.setFrame(self.ui.clip.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        self.ui.clip.addSubview(&view);
        self.ui.mounted = Some((tab.id, view));
        self.content.tab_shown(tab.id);
        tracing::debug!(tab = %tab.id, title = %tab.display_title(), "tab view mounted");
    }

    fn update_texts(&mut self) {
        for space in self.browser.spaces() {
            let Some(page) = self.ui.pages.get(&space.id()) else {
                continue;
            };
            for (item, row) in &page.rows {
                let Some(tab) = item.tab().and_then(|t| self.browser.tab(t)) else {
                    continue;
                };
                let title = tab.display_title();
                if let Some(t) = &row.title {
                    set_text(t, &title);
                }
                set_text(&row.letter, &tab.badge().to_string());
                row.root.setToolTip(Some(&NSString::from_str(&title)));
            }
        }
    }

    fn update_fills(&self) {
        for space in self.browser.spaces() {
            let Some(page) = self.ui.pages.get(&space.id()) else {
                continue;
            };
            let is_active_space = space.id() == self.browser.active_space().id();
            for (item, row) in &page.rows {
                let selected = item.tab().is_some_and(|t| space.active() == Some(t));
                let hovered = is_active_space
                    && match self.hover {
                        Some(SidebarHit::Item(i)) => i == *item,
                        Some(SidebarHit::Close(t)) => *item == SidebarItem::Tab(t),
                        None => false,
                    };
                let fill = match item {
                    SidebarItem::Pinned(_) => Fill::Tile { selected, hovered },
                    _ => Fill::Row { selected, hovered },
                };
                row.root.set_fill(fill);
                if let Some(close) = &row.close {
                    close.setHidden(!hovered);
                }
            }
        }
        let active = self.browser.active_space_index();
        for (i, dot) in self.ui.dots.iter().enumerate() {
            dot.set_fill(Fill::Dot {
                active: i == active,
            });
        }
    }

    fn apply_frames(&self, chrome: &ChromeLayout) {
        let ui = &self.ui;
        let root = ui.root.bounds();
        ui.backdrop.setFrame(root);

        // Page content.
        ui.card.setFrame(ns_rect(chrome.content));
        ui.card.set_radius(chrome.content_radius);
        ui.card.set_shadow(chrome.content_inset);
        let inner = Rect::new(0.0, 0.0, chrome.content.width, chrome.content.height);
        ui.clip.setFrame(ns_rect(inner));
        ui.clip.set_radius(chrome.content_radius);

        // Sidebar.
        let sb = chrome.sidebar;
        ui.sidebar_host.setFrame(ns_rect(sb));
        ui.sidebar_host.set_radius(chrome.sidebar_radius);
        ui.sidebar_host.set_shadow(chrome.sidebar_floats);
        let local = Rect::new(0.0, 0.0, sb.width, sb.height);
        ui.sidebar_fx.setFrame(ns_rect(local));
        if let Some(layer) = ui.sidebar_fx.layer() {
            layer.setCornerRadius(chrome.sidebar_radius);
            layer.setMasksToBounds(chrome.sidebar_radius > 0.0);
        }
        ui.sidebar.setFrame(ns_rect(local));
        ui.pages_clip.setFrame(ns_rect(Rect::new(
            0.0,
            0.0,
            sb.width,
            (sb.height - BOTTOM_BAR_HEIGHT).max(0.0),
        )));

        let active = self.browser.active_space_index();
        let offset = self.swipe_offset();
        let dragged = self.drag.filter(|d| d.active).map(|d| d.item);
        for (index, space) in self.browser.spaces().iter().enumerate() {
            let Some(page) = ui.pages.get(&space.id()) else {
                continue;
            };
            page.view.setFrame(ns_rect(layout::page_frame(
                index, active, sb.width, sb.height, offset,
            )));
            let layout = layout::layout_space(space, sb.width);
            page.header.setFrame(ns_rect(layout.header));
            for (item, rect) in &layout.items {
                if Some(*item) == dragged {
                    continue;
                }
                if let Some(row) = page.rows.get(item) {
                    row.root.setFrame(ns_rect(*rect));
                }
            }
        }

        let dots = layout::space_dots(sb.width, sb.height, ui.dots.len());
        for (dot, target) in ui.dots.iter().zip(dots) {
            let (cx, cy) = target.center();
            let size = 7.0;
            dot.setFrame(ns_rect(Rect::new(
                cx - size / 2.0,
                cy - size / 2.0,
                size,
                size,
            )));
        }
    }

    fn sync_command(&mut self, chrome: &ChromeLayout) {
        let open = self.command.is_open();
        let cv = &mut self.ui.command;
        if !open {
            if cv.shown {
                tracing::debug!("command bar closed");
                cv.shown = false;
                cv.scrim.setHidden(true);
                cv.host.setHidden(true);
                self.ui.window.makeFirstResponder(None);
            }
            return;
        }

        let items = self.command.items();
        let frame = layout::command_bar_frame(chrome.content, items.len());
        let opening = !cv.shown;
        tracing::trace!(?frame, opening, items = items.len(), "command bar");
        cv.scrim.setFrame(self.ui.root.bounds());
        cv.host.setFrame(ns_rect(frame));
        let local = Rect::new(0.0, 0.0, frame.width, frame.height);
        cv.panel.setFrame(ns_rect(local));
        cv.body.setFrame(ns_rect(local));
        if let Some(icon) = &cv.icon {
            icon.setFrame(ns_rect(Rect::new(
                18.0,
                (COMMAND_INPUT_HEIGHT - 20.0) / 2.0,
                20.0,
                20.0,
            )));
        }
        place_label(&cv.field, 48.0, frame.width - 64.0, COMMAND_INPUT_HEIGHT);
        cv.separator.setHidden(items.is_empty());
        cv.separator.setFrame(ns_rect(Rect::new(
            0.0,
            COMMAND_INPUT_HEIGHT,
            frame.width,
            1.0,
        )));
        cv.results.setFrame(ns_rect(Rect::new(
            0.0,
            COMMAND_INPUT_HEIGHT + 1.0,
            frame.width,
            frame.height - COMMAND_INPUT_HEIGHT - 1.0,
        )));

        let selected = self.command.selected();
        for (i, row) in cv.rows.iter().enumerate() {
            let Some(item) = items.get(i) else {
                row.root.setHidden(true);
                continue;
            };
            row.root.setHidden(false);
            #[allow(clippy::cast_precision_loss)]
            let y = COMMAND_LIST_PAD + i as f64 * COMMAND_ROW_HEIGHT;
            let width = frame.width - 12.0;
            row.root
                .setFrame(ns_rect(Rect::new(6.0, y, width, COMMAND_ROW_HEIGHT)));
            row.root.set_fill(Fill::Result {
                selected: i == selected,
            });
            set_text(&row.title, &item.title);
            set_text(&row.subtitle, &item.subtitle);
            set_text(&row.hint, item.hint);
            row.hint.setHidden(i != selected);
            let text_w = width - 24.0 - 110.0;
            row.title
                .setFrame(ns_rect(Rect::new(12.0, 5.0, text_w, 18.0)));
            row.subtitle
                .setFrame(ns_rect(Rect::new(12.0, 23.0, text_w, 16.0)));
            row.subtitle.setHidden(item.subtitle.is_empty());
            place_label(&row.hint, width - 112.0, 100.0, COMMAND_ROW_HEIGHT);
        }

        if opening {
            cv.shown = true;
            cv.field
                .setStringValue(&NSString::from_str(self.command.query()));
            cv.scrim.setHidden(false);
            cv.host.setHidden(false);
            cv.host.setAlphaValue(0.0);
            let host = cv.host.clone();
            animate(FADE_DURATION, || host.setAlphaValue(1.0));
            self.ui.window.makeFirstResponder(Some(&cv.field));
            // Cmd+L selects the whole URL so typing replaces it.
            // SAFETY: selectText: accepts a nil sender.
            unsafe { cv.field.selectText(None) };
        }
    }
}

fn handler(controller: &ChromeController) -> Handler {
    let weak = Weak::from(controller);
    Box::new(move |source, event| {
        weak.load()
            .and_then(|c| c.with_state(|s| s.handle(source, event)))
            .unwrap_or(false)
    })
}

fn effect_view(
    mtm: MainThreadMarker,
    material: NSVisualEffectMaterial,
    blending: NSVisualEffectBlendingMode,
) -> Retained<NSVisualEffectView> {
    let fx = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::ZERO);
    fx.setMaterial(material);
    fx.setBlendingMode(blending);
    fx.setState(NSVisualEffectState::FollowsWindowActiveState);
    fx.setWantsLayer(true);
    fx
}

fn fill_mask() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}

fn build_row(mtm: MainThreadMarker, item: SidebarItem, rect: Rect) -> RowViews {
    let (w, h) = (rect.width, rect.height);
    match item {
        SidebarItem::Pinned(_) => {
            let root = Surface::new(
                mtm,
                Fill::Tile {
                    selected: false,
                    hovered: false,
                },
                10.0,
            );
            root.setFrame(ns_rect(rect));
            let size = 20.0;
            let badge = Surface::new(mtm, Fill::Badge, 5.0);
            badge.setFrame(ns_rect(Rect::new(
                (w - size) / 2.0,
                (h - size) / 2.0,
                size,
                size,
            )));
            badge.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMaxXMargin,
            );
            let letter = label(mtm, "", 11.0, Weight::Semibold, &NSColor::labelColor());
            center_text(&letter);
            place_label(&letter, 0.0, size, size);
            badge.addSubview(&letter);
            root.addSubview(&badge);
            RowViews {
                root,
                letter,
                title: None,
                close: None,
            }
        }
        SidebarItem::Tab(_) => {
            let root = Surface::new(
                mtm,
                Fill::Row {
                    selected: false,
                    hovered: false,
                },
                8.0,
            );
            root.setFrame(ns_rect(rect));
            let size = 16.0;
            let badge = Surface::new(mtm, Fill::Badge, 4.0);
            badge.setFrame(ns_rect(Rect::new(9.0, (h - size) / 2.0, size, size)));
            let letter = label(mtm, "", 9.5, Weight::Semibold, &NSColor::labelColor());
            center_text(&letter);
            place_label(&letter, 0.0, size, size);
            badge.addSubview(&letter);
            root.addSubview(&badge);

            let title = label(mtm, "", 13.0, Weight::Regular, &NSColor::labelColor());
            place_label(&title, 33.0, w - 33.0 - 28.0, h);
            title.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&title);

            let close = label(
                mtm,
                "\u{00d7}",
                15.0,
                Weight::Regular,
                &NSColor::secondaryLabelColor(),
            );
            center_text(&close);
            place_label(&close, w - 26.0, 20.0, h);
            close.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            close.setHidden(true);
            root.addSubview(&close);
            RowViews {
                root,
                letter,
                title: Some(title),
                close: Some(close),
            }
        }
        SidebarItem::NewTab => {
            let root = Surface::new(
                mtm,
                Fill::Row {
                    selected: false,
                    hovered: false,
                },
                8.0,
            );
            root.setFrame(ns_rect(rect));
            let letter = label(
                mtm,
                "+",
                15.0,
                Weight::Regular,
                &NSColor::secondaryLabelColor(),
            );
            center_text(&letter);
            place_label(&letter, 7.0, 20.0, h);
            root.addSubview(&letter);
            let title = label(
                mtm,
                "New Tab",
                13.0,
                Weight::Regular,
                &NSColor::secondaryLabelColor(),
            );
            place_label(&title, 33.0, w - 33.0, h);
            title.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&title);
            RowViews {
                root,
                letter,
                title: None,
                close: None,
            }
        }
    }
}

fn build_command(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> CommandViews {
    let scrim = EventView::new(mtm, Source::Scrim, true, false);
    scrim.set_handler(handler(controller));
    scrim.setHidden(true);
    root.addSubview(&scrim);

    let host = Surface::new(mtm, Fill::Clear, COMMAND_RADIUS);
    host.set_shadow(true);
    host.setHidden(true);
    root.addSubview(&host);

    let panel = effect_view(
        mtm,
        NSVisualEffectMaterial::Popover,
        NSVisualEffectBlendingMode::WithinWindow,
    );
    panel.setState(NSVisualEffectState::Active);
    if let Some(layer) = panel.layer() {
        layer.setCornerRadius(COMMAND_RADIUS);
        layer.setMasksToBounds(true);
    }
    host.addSubview(&panel);
    // NSVisualEffectView is not flipped. A flipped surface inside it keeps top-down frames.
    let body = Surface::new(mtm, Fill::Clear, 0.0);
    body.setAutoresizingMask(fill_mask());
    panel.addSubview(&body);

    let icon = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str("magnifyingglass"),
        None,
    )
    .map(|image| {
        let view = NSImageView::imageViewWithImage(&image, mtm);
        view.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        body.addSubview(&view);
        view
    });

    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setFont(Some(&NSFont::systemFontOfSize(20.0)));
    field.setPlaceholderString(Some(&NSString::from_str("Search or enter address")));
    field.setUsesSingleLineMode(true);
    if let Some(cell) = field.cell() {
        cell.setScrollable(true);
        cell.setWraps(false);
    }
    // SAFETY: the controller outlives the field; both live as long as the window.
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(controller))) };
    body.addSubview(&field);

    let separator = Surface::new(mtm, Fill::Separator, 0.0);
    body.addSubview(&separator);

    let results = EventView::new(mtm, Source::Results, true, false);
    results.set_handler(handler(controller));
    results.track_pointer();
    body.addSubview(&results);

    let rows = (0..MAX_ITEMS)
        .map(|_| {
            let root = Surface::new(mtm, Fill::Result { selected: false }, 8.0);
            let title = label(mtm, "", 13.5, Weight::Medium, &NSColor::labelColor());
            let subtitle = label(
                mtm,
                "",
                11.5,
                Weight::Regular,
                &NSColor::secondaryLabelColor(),
            );
            let hint = label(
                mtm,
                "",
                11.5,
                Weight::Regular,
                &NSColor::tertiaryLabelColor(),
            );
            hint.setAlignment(objc2_app_kit::NSTextAlignment::Right);
            root.addSubview(&title);
            root.addSubview(&subtitle);
            root.addSubview(&hint);
            root.setHidden(true);
            results.addSubview(&root);
            ResultViews {
                root,
                title,
                subtitle,
                hint,
            }
        })
        .collect();

    CommandViews {
        scrim,
        host,
        panel,
        body,
        icon,
        field,
        separator,
        results,
        rows,
        shown: false,
    }
}

fn build_ui(mtm: MainThreadMarker, controller: &ChromeController) -> Ui {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1280.0, 820.0));
    // SAFETY: standard window initializer with valid arguments.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: we keep our own strong reference, so AppKit must not release it on close.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str("tandem"));
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarAppearsTransparent(true);
    window.setMinSize(NSSize::new(640.0, 420.0));
    window.setDelegate(Some(ProtocolObject::from_ref(controller)));

    let root = EventView::new(mtm, Source::Root, false, true);
    root.set_handler(handler(controller));
    root.track_pointer();

    let backdrop = effect_view(
        mtm,
        NSVisualEffectMaterial::Sidebar,
        NSVisualEffectBlendingMode::BehindWindow,
    );
    root.addSubview(&backdrop);

    let card = Surface::new(mtm, Fill::Page, layout::CONTENT_RADIUS);
    root.addSubview(&card);
    let clip = Surface::new(mtm, Fill::Page, layout::CONTENT_RADIUS);
    clip.set_clips(true);
    clip.setAutoresizingMask(fill_mask());
    card.addSubview(&clip);
    let empty = label(
        mtm,
        "No tabs. Press \u{2318}T to open one.",
        13.0,
        Weight::Regular,
        &NSColor::tertiaryLabelColor(),
    );
    center_text(&empty);
    empty.setFrame(NSRect::new(
        NSPoint::new(0.0, 300.0),
        NSSize::new(800.0, 20.0),
    ));
    empty.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewMinYMargin
            | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
    clip.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(800.0, 620.0),
    ));
    clip.addSubview(&empty);

    let sidebar_host = Surface::new(mtm, Fill::Clear, 0.0);
    root.addSubview(&sidebar_host);
    let sidebar_fx = effect_view(
        mtm,
        NSVisualEffectMaterial::Sidebar,
        NSVisualEffectBlendingMode::BehindWindow,
    );
    sidebar_host.addSubview(&sidebar_fx);
    let sidebar = EventView::new(mtm, Source::Sidebar, true, false);
    sidebar.set_handler(handler(controller));
    sidebar.track_pointer();
    sidebar_fx.addSubview(&sidebar);
    let pages_clip = Surface::new(mtm, Fill::Clear, 0.0);
    pages_clip.set_clips(true);
    sidebar.addSubview(&pages_clip);

    let command = build_command(mtm, controller, &root);

    window.setContentView(Some(&root));
    window.center();

    Ui {
        window,
        root,
        backdrop,
        card,
        clip,
        empty,
        sidebar_host,
        sidebar_fx,
        sidebar,
        pages_clip,
        pages: HashMap::new(),
        dots: Vec::new(),
        command,
        mounted: None,
    }
}
