//! The controller: owns the model and the views, and keeps them in step.
//!
//! Every change goes the same way. An event or command updates the model, then
//! [`State::render`] makes the views match it. Rendering is idempotent: it
//! creates missing views, removes stale ones, then sets every frame inside one
//! Core Animation group. Animations fall out of that: a frame that changed
//! slides, one that did not stays put.

mod find;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObjectProtocol, ProtocolObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSControl, NSControlSize,
    NSControlTextEditingDelegate, NSFocusRingType, NSImage, NSImageScaling, NSImageView,
    NSMenuItem, NSProgressIndicator, NSProgressIndicatorStyle, NSTextField, NSTextFieldDelegate,
    NSTextView, NSView, NSWindow, NSWindowButton, NSWindowDelegate, NSWindowStyleMask,
    NSWindowTitleVisibility,
};
use objc2_foundation::{NSData, NSNotification, NSObject, NSPoint, NSRect, NSSize, NSString};
use tandem_core::{Control, TabId};

use super::content::ContentSource;
use super::style::{
    self, COMPACT_DURATION, FADE_DURATION, PEEK_DURATION, ROWS_DURATION, SPACE_DURATION, animate,
    breathe, center_text, color, font, label, ns_rect, place_label, set_text, symbol, symbol_view,
    text_width,
};
use super::views::{
    EventView, Fill, Handler, Outline, Pointer, ScrollPhase, Source, Surface, ViewEvent,
};
use crate::model::command::MAX_ITEMS;
use crate::model::layout::{
    self, ADDRESS_RADIUS, BOTTOM_BAR_HEIGHT, COMMAND_INPUT_HEIGHT, COMMAND_LIST_PAD,
    COMMAND_ROW_HEIGHT, ChromeHit, ChromeLayout, Rect, SPACE_TOP, SidebarChrome, SidebarHit,
    SidebarItem, ToolbarButton,
};
use crate::model::{
    Browser, Command, CommandBar, CommandMode, CommandOutcome, NavState, Section, Sidebar, SpaceId,
};
use crate::tokens::{Color, Face, HAIRLINE, SHEET_OUTLINE, TypeStyle, Weight, radius, space, text};

/// Pointer travel before a press on a tab becomes a drag, in points.
const DRAG_SLOP: f64 = 4.0;
/// Fraction of the sidebar width a swipe must travel to switch spaces.
const SWIPE_FRACTION: f64 = 0.22;
/// How much a swipe past the first or last space moves, as a fraction of the finger travel.
const RUBBER_BAND: f64 = 0.25;
/// Corner radius of the command bar: a floating panel.
const COMMAND_RADIUS: f64 = radius::SHEET;

/// Size of the favicon, or its stand-in, in a tab row.
const ROW_BADGE: f64 = space::S16;
/// Corner radius of the stand-in favicon. Smaller than any token, to suit its size.
const BADGE_RADIUS: f64 = 4.5;
/// Point size of the smallest glyphs: fold chevrons and close crosses.
const ICON_TINY: f64 = 9.0;
/// Size of a status dot: the working dot and the needs-you dot.
const STATUS_DOT: f64 = 6.0;
/// Size of a tab row's close button.
const CLOSE_BUTTON: f64 = 20.0;
/// Widest agent status at the right of a tab row.
const STATUS_WIDTH: f64 = 74.0;
/// Height of the control pill over an agent's page.
const PILL_HEIGHT: f64 = space::S32;

/// The pill over the page of a tab an agent owns: who drives it and the
/// one action the human can take.
struct PillViews {
    host: Retained<EventView>,
    body: Retained<Surface>,
    dot: Retained<Surface>,
    message: Retained<NSTextField>,
    action: Retained<NSTextField>,
}

/// Views for one row or tile in the sidebar.
struct RowViews {
    root: Retained<Surface>,
    badge: Option<Retained<Surface>>,
    letter: Option<Retained<NSTextField>>,
    /// Tab rows only: the site's favicon, and the bytes it shows now.
    favicon: Option<(Retained<NSImageView>, ShownFavicon)>,
    title: Option<Retained<NSTextField>>,
    close: Option<Retained<Surface>>,
    spinner: Option<Retained<NSProgressIndicator>>,
    emphasis: std::cell::Cell<bool>,
    /// Tab rows only: who drives an agent's tab, and a dot that pulses while it does.
    status: Option<Retained<NSTextField>>,
    pulse: Option<Retained<Surface>>,
    /// Group headers only: the fold chevron and the tab count.
    chevron: Option<(Retained<NSImageView>, std::cell::Cell<&'static str>)>,
    count: Option<Retained<NSTextField>>,
}

/// The PNG bytes a favicon view shows now, so it is only decoded again on change.
type ShownFavicon = RefCell<Option<Arc<[u8]>>>;

/// Shows `png` in a tab row's favicon view, decoding it only when it changes.
/// Returns true when the view shows an image.
fn show_favicon(view: &NSImageView, shown: &ShownFavicon, png: Option<&Arc<[u8]>>) -> bool {
    let same = match (shown.borrow().as_ref(), png) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if !same {
        let image = png.and_then(|bytes| {
            let data = NSData::with_bytes(bytes);
            NSImage::initWithData(NSImage::alloc(), &data)
        });
        view.setImage(image.as_deref());
        view.setHidden(image.is_none());
        shown.replace(png.cloned());
    }
    !view.isHidden()
}

/// Views for one space's page in the sidebar.
struct PageViews {
    view: Retained<Surface>,
    header: Retained<NSTextField>,
    rows: HashMap<SidebarItem, RowViews>,
}

/// Views for one toolbar button.
struct ToolViews {
    root: Retained<Surface>,
    icon: Retained<NSImageView>,
    /// Symbol shown now, so it is only swapped when it changes.
    symbol: std::cell::Cell<&'static str>,
}

/// The address bar's views.
struct AddressViews {
    root: Retained<Surface>,
    icon: Retained<NSImageView>,
    symbol: std::cell::Cell<&'static str>,
    text: Retained<NSTextField>,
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
    panel: Retained<Surface>,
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
    backdrop: Retained<Surface>,
    card: Retained<Surface>,
    clip: Retained<Surface>,
    empty: Retained<NSTextField>,
    sidebar_host: Retained<Surface>,
    sidebar_bg: Retained<Surface>,
    sidebar: Retained<EventView>,
    pages_clip: Retained<Surface>,
    pages: HashMap<SpaceId, PageViews>,
    tools: Vec<(ToolbarButton, ToolViews)>,
    address: AddressViews,
    brand: Retained<Surface>,
    pill: PillViews,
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
    chrome_hover: Option<ChromeHit>,
    drag: Option<Drag>,
    swipe: Option<f64>,
    shown_space: usize,
    quit_on_close: bool,
    find: find::FindBar,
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

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            match Command::from_tag(item.tag()) {
                Some(
                    command @ (Command::Find
                    | Command::FindNext
                    | Command::FindPrevious
                    | Command::CloseFind),
                ) => self.with_state(|s| s.find_enabled(command)).unwrap_or(false),
                _ => true,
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
        let find = find::FindBar::new(mtm, &this, &ui.root, &ui.command.scrim);
        let shown_space = browser.active_space_index();
        *this.ivars().state.borrow_mut() = Some(State {
            mtm,
            browser,
            sidebar: Sidebar::default(),
            command: CommandBar::default(),
            content,
            tab_views: HashMap::new(),
            hover: None,
            chrome_hover: None,
            drag: None,
            swipe: None,
            shown_space,
            quit_on_close: false,
            find,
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

    /// Sets a tab's favicon from PNG bytes, as the page reports it.
    pub(crate) fn set_tab_favicon(&mut self, tab: TabId, png: Vec<u8>) {
        let same = self
            .browser
            .tab(tab)
            .is_some_and(|t| t.favicon.as_deref() == Some(png.as_slice()));
        if !same && self.browser.set_favicon(tab, Some(png.into())).is_ok() {
            self.render(0.0);
        }
    }

    /// Sets a tab's loading and history state, as the page reports it.
    pub(crate) fn set_tab_nav(&mut self, tab: TabId, nav: NavState) {
        if self.browser.tab(tab).is_some_and(|t| t.nav != nav)
            && self.browser.set_nav(tab, nav).is_ok()
        {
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
            Command::Find | Command::FindNext | Command::FindPrevious | Command::CloseFind => {
                self.find_command(command);
                return;
            }
            Command::Back | Command::Forward | Command::Reload | Command::Stop => {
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
                Source::Pill,
                ViewEvent::Pointer {
                    kind: Pointer::Down,
                    ..
                },
            ) => {
                self.pill_click();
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

    /// Right edge and vertical centre of the traffic lights in sidebar coordinates.
    fn traffic_lights(&self, chrome: &ChromeLayout) -> Option<(f64, f64)> {
        if !chrome.traffic_lights {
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
    fn sidebar_chrome(&self) -> SidebarChrome {
        let bounds = self.ui.root.bounds().size;
        let chrome = layout::chrome_layout(bounds.width, bounds.height, &self.sidebar);
        layout::sidebar_chrome(chrome.sidebar.width, self.traffic_lights(&chrome))
    }

    /// The human pressed the control pill: take over from a working agent, or
    /// hand the tab back to the agent.
    fn pill_click(&mut self) {
        let Some((tab, control)) = self
            .browser
            .active_tab()
            .and_then(|t| t.agent.as_ref().map(|a| (t.id, a.control.clone())))
        else {
            return;
        };
        let next = match control {
            Control::Agent => Control::Human,
            Control::AwaitingHuman { .. } | Control::Human => Control::Agent,
        };
        tracing::info!(%tab, ?next, "human changed agent control");
        if self.browser.set_control(tab, next.clone()).is_ok() {
            self.content.control_changed(tab, &next);
            self.render(FADE_DURATION);
        }
    }

    /// Sets who controls an agent's tab, as the broker reports it.
    pub(crate) fn set_control(&mut self, tab: TabId, control: Control) {
        if self.browser.set_control(tab, control).is_ok() {
            self.render(FADE_DURATION);
        }
    }

    /// Opens a tab for an agent in the active space. The human's view stays put.
    pub(crate) fn open_agent_tab(&mut self, agent: &str, url: &str) -> TabId {
        let tab = self.browser.open_agent_tab(agent, url, "");
        self.render(ROWS_DURATION);
        tab
    }

    /// A press on the toolbar or address bar.
    fn chrome_click(&mut self, hit: ChromeHit) {
        let command = match hit {
            ChromeHit::Address => Command::EditUrl,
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
        self.perform(command);
    }

    fn sidebar_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let (width, height) = self.sidebar_size();
        if y < SPACE_TOP {
            let hit = self.sidebar_chrome().hit(x, y);
            if self.hover.take().is_some() {
                self.update_fills();
            }
            if hit != self.chrome_hover && matches!(kind, Pointer::Moved | Pointer::Exited) {
                self.chrome_hover = if kind == Pointer::Exited { None } else { hit };
                self.update_toolbar();
            }
            return match (kind, hit) {
                (Pointer::Down, Some(hit)) => {
                    self.chrome_click(hit);
                    true
                }
                (Pointer::Down, None) => false,
                _ => true,
            };
        }
        if self.chrome_hover.take().is_some() {
            self.update_toolbar();
        }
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
                if self.chrome_hover.take().is_some() {
                    self.update_toolbar();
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
                    Some(SidebarHit::Item(SidebarItem::Header(section))) => {
                        self.browser.toggle_collapsed(section);
                        self.render(ROWS_DURATION);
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
                if let (Some(rect), Some(tab)) = (layout.rect_of(drag.item), drag.item.tab()) {
                    let frame = Rect::new(rect.x, y - drag.grab.1, rect.width, rect.height);
                    if let Some(row) = self.active_row(drag.item) {
                        row.root.setFrame(ns_rect(frame));
                    }
                    // Aim with the row's centre, not the pointer, so a drag feels the same
                    // wherever the row was grabbed.
                    let current = self.browser.active_space().position(tab);
                    let agent = self.browser.tab(tab).is_some_and(|t| t.agent.is_some());
                    let target = layout.drop_target(frame.center().1, agent);
                    if let Some((section, index)) = target
                        && target != current
                    {
                        let _ = self.browser.move_to(tab, section, index);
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
        self.update_toolbar();

        let top = layout::sidebar_chrome(chrome.sidebar.width, self.traffic_lights(&chrome));
        animate(duration, || self.apply_frames(&chrome, &top));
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
        self.sync_pill(&chrome);
        self.sync_find(&chrome);
        self.sync_command(&chrome);
    }

    /// Shows the control pill and page outline while the active tab belongs to an agent.
    fn sync_pill(&self, chrome: &ChromeLayout) {
        let pill = &self.ui.pill;
        let agent = self.browser.active_tab().and_then(|t| t.agent.as_ref());
        let Some(agent) = agent else {
            pill.host.setHidden(true);
            self.ui.card.set_outline(None);
            breathe(&pill.dot, false);
            return;
        };
        // The state's color: the accent while the agent works, needs-you while it waits.
        let (message, action, tone) = match &agent.control {
            Control::Agent => (
                format!("{} is working in this tab", agent.name),
                "Take over",
                Some(Color::Accent),
            ),
            Control::AwaitingHuman { reason } if reason.trim().is_empty() => (
                format!("{} needs you", agent.name),
                "Hand back",
                Some(Color::NeedsYou),
            ),
            Control::AwaitingHuman { reason } => (
                format!("{} needs you: {reason}", agent.name),
                "Hand back",
                Some(Color::NeedsYou),
            ),
            Control::Human => ("You have control".to_owned(), "Hand back", None),
        };
        set_text(&pill.message, &message);
        set_text(&pill.action, action);
        self.ui.card.set_outline(tone.map(|color| Outline {
            color,
            width: SHEET_OUTLINE,
        }));
        pill.body.set_outline(tone.map(|color| Outline {
            color,
            width: HAIRLINE,
        }));
        if let Some(tone) = tone {
            pill.dot.set_fill(Fill::Status(tone));
        }
        pill.dot.setHidden(tone.is_none());
        breathe(&pill.dot, matches!(agent.control, Control::Agent));

        let pad = space::S12;
        let gap = space::S12;
        let dot_w = if tone.is_some() {
            STATUS_DOT + space::S8
        } else {
            0.0
        };
        let msg_w = text_width(&pill.message);
        let act_w = text_width(&pill.action);
        let max_w = (chrome.content.width - space::S48).max(160.0);
        let width = (pad + dot_w + msg_w + gap + act_w + pad).min(max_w);
        let c = chrome.content;
        let frame = Rect::new(
            (c.x + (c.width - width) / 2.0).round(),
            c.y + space::S12,
            width,
            PILL_HEIGHT,
        );
        pill.host.setFrame(ns_rect(frame));
        pill.body
            .setFrame(ns_rect(Rect::new(0.0, 0.0, width, PILL_HEIGHT)));
        pill.dot.setFrame(ns_rect(Rect::new(
            pad,
            (PILL_HEIGHT - STATUS_DOT) / 2.0,
            STATUS_DOT,
            STATUS_DOT,
        )));
        let act_x = width - pad - act_w;
        place_label(
            &pill.message,
            pad + dot_w,
            act_x - gap - pad - dot_w,
            PILL_HEIGHT,
        );
        place_label(&pill.action, act_x, act_w, PILL_HEIGHT);
        pill.host.setHidden(false);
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
                let header = label(mtm, space.name(), text::CAPTION, Face::Ui, Color::Ink3);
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
                if let SidebarItem::Header(section) = item {
                    if let Some(count) = &row.count {
                        let n = space.section(*section).len();
                        set_text(count, &if n == 0 { String::new() } else { n.to_string() });
                    }
                    if let Some((chevron, shown)) = &row.chevron {
                        let name = if space.is_collapsed(*section) {
                            "chevron.right"
                        } else {
                            "chevron.down"
                        };
                        if shown.replace(name) != name {
                            chevron.setImage(symbol(name, ICON_TINY, Weight::Medium).as_deref());
                        }
                    }
                    continue;
                }
                let Some(tab) = item.tab().and_then(|t| self.browser.tab(t)) else {
                    continue;
                };
                let title = tab.display_title();
                if let Some(t) = &row.title {
                    set_text(t, &title);
                }
                let icon = row
                    .favicon
                    .as_ref()
                    .is_some_and(|(view, shown)| show_favicon(view, shown, tab.favicon.as_ref()));
                if let Some(letter) = &row.letter {
                    letter.setHidden(icon);
                    set_text(letter, &tab.badge().to_string());
                    // Agent tabs wear an inverted badge, so they read apart at a glance.
                    let agent = tab.agent.is_some();
                    let ink = if agent { Color::Paper } else { Color::Ink };
                    letter.setTextColor(Some(&color(ink)));
                    if let Some(badge) = &row.badge {
                        let fill = match (icon, agent) {
                            (true, _) => Fill::Clear,
                            (false, true) => Fill::AgentBadge,
                            (false, false) => Fill::Badge,
                        };
                        badge.set_fill(fill);
                    }
                }
                if let Some(status) = &row.status {
                    let text = match &tab.agent {
                        None => String::new(),
                        Some(a) => match a.control {
                            Control::Agent => a.name.clone(),
                            Control::AwaitingHuman { .. } => "needs you".to_owned(),
                            Control::Human => "you".to_owned(),
                        },
                    };
                    set_text(status, &text);
                    // The agent's name speaks in the accent. "needs you" is a status label.
                    let tint = match tab.agent.as_ref().map(|a| &a.control) {
                        Some(Control::Agent) => Color::Accent,
                        Some(Control::AwaitingHuman { .. }) => Color::NeedsYou,
                        _ => Color::Ink3,
                    };
                    status.setTextColor(Some(&color(tint)));
                }
                if let Some(spinner) = &row.spinner {
                    let loading = tab.nav.loading;
                    if spinner.isHidden() == loading {
                        spinner.setHidden(!loading);
                        // SAFETY: both accept a nil sender.
                        unsafe {
                            if loading {
                                spinner.startAnimation(None);
                            } else {
                                spinner.stopAnimation(None);
                            }
                        }
                        if let Some(badge) = &row.badge {
                            badge.setHidden(loading);
                        }
                    }
                }
                row.root.setToolTip(Some(&NSString::from_str(&title)));
            }
        }

        // Address bar.
        let address = &self.ui.address;
        let active = self.browser.active_tab();
        let text = active
            .map(crate::model::Tab::address_label)
            .unwrap_or_default();
        let (shown, tint, icon) = if text.is_empty() {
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
    }

    /// Hover fills, icons and enabled state of the toolbar and address bar.
    fn update_toolbar(&self) {
        let nav = self.browser.active_tab().map(|t| t.nav).unwrap_or_default();
        let has_tab = self.browser.active_tab().is_some();
        for (button, views) in &self.ui.tools {
            let (name, enabled, tip) = match button {
                ToolbarButton::Sidebar => ("sidebar.left", true, "Toggle sidebar  \u{2318}S"),
                ToolbarButton::Back => ("chevron.left", nav.can_go_back, "Back  \u{2318}["),
                ToolbarButton::Forward => {
                    ("chevron.right", nav.can_go_forward, "Forward  \u{2318}]")
                }
                ToolbarButton::Reload if nav.loading => ("xmark", true, "Stop  \u{2318}."),
                ToolbarButton::Reload => ("arrow.clockwise", has_tab, "Reload  \u{2318}R"),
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
        self.ui.address.root.set_fill(Fill::Address {
            hovered: self.chrome_hover == Some(ChromeHit::Address),
        });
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
                row.root.set_fill(Fill::Row { selected, hovered });
                let control = item
                    .tab()
                    .and_then(|t| self.browser.tab(t))
                    .and_then(|t| t.agent.as_ref())
                    .map(|a| &a.control);
                let driving = matches!(control, Some(Control::Agent));
                let needs = matches!(control, Some(Control::AwaitingHuman { .. }));
                // An agent at work outlines its row in the accent. A row waiting on
                // you shows only its needs-you dot and label.
                row.root.set_outline(driving.then_some(Outline {
                    color: Color::Accent,
                    width: HAIRLINE,
                }));
                // On an agent row the status gives way to the close button on hover.
                let show_status = control.is_some() && !hovered;
                if let Some(status) = &row.status {
                    status.setHidden(!show_status);
                }
                if let (Some(dot), Some(status)) = (&row.pulse, &row.status) {
                    let on = show_status && (driving || needs);
                    dot.setHidden(!on);
                    if on {
                        dot.set_fill(Fill::Status(if driving {
                            Color::Accent
                        } else {
                            Color::NeedsYou
                        }));
                        let text_w = text_width(status).min(STATUS_WIDTH);
                        let bounds = row.root.bounds();
                        let x = bounds.size.width - space::S8 - text_w - space::S4 - STATUS_DOT;
                        dot.setFrame(ns_rect(Rect::new(
                            x,
                            ((bounds.size.height - STATUS_DOT) / 2.0).round(),
                            STATUS_DOT,
                            STATUS_DOT,
                        )));
                    }
                    breathe(dot, on && driving);
                }
                if let Some(close) = &row.close {
                    let close_hidden = if control.is_some() {
                        !hovered
                    } else {
                        !hovered && !selected
                    };
                    close.setHidden(close_hidden);
                    let on_close = is_active_space
                        && item
                            .tab()
                            .is_some_and(|t| self.hover == Some(SidebarHit::Close(t)));
                    close.set_fill(Fill::Tool { hovered: on_close });
                }
                if let Some(title) = &row.title
                    && row.emphasis.replace(selected) != selected
                {
                    let weight = if selected {
                        Weight::Medium
                    } else {
                        Weight::Regular
                    };
                    let style = TypeStyle {
                        weight,
                        ..text::BODY
                    };
                    title.setFont(Some(&font(self.mtm, style, Face::Ui)));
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
        ui.clip.set_radius(chrome.content_radius);

        // Sidebar.
        let sb = chrome.sidebar;
        ui.sidebar_host.setFrame(ns_rect(sb));
        ui.sidebar_host.set_radius(chrome.sidebar_radius);
        ui.sidebar_host.set_shadow(chrome.sidebar_floats);
        let local = Rect::new(0.0, 0.0, sb.width, sb.height);
        ui.sidebar_bg.setFrame(ns_rect(local));
        ui.sidebar_bg.set_radius(chrome.sidebar_radius);
        ui.sidebar_bg.set_clips(chrome.sidebar_radius > 0.0);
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
        let text_x = space::S12 + icon + space::S8;
        place_label(
            &ui.address.text,
            text_x,
            a.width - text_x - space::S12,
            a.height,
        );

        ui.brand.setFrame(ns_rect(layout::brand_frame(sb.height)));
        // The wordmark gives way to the space dots in a narrow sidebar.
        let dots = layout::space_dots(sb.width, sb.height, ui.dots.len());
        let brand_room = dots.first().map_or(sb.width, |d| d.x) - layout::brand_frame(sb.height).x;
        ui.brand
            .setAlphaValue(if brand_room >= 84.0 { 1.0 } else { 0.0 });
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
            let size = text::TITLE.line;
            icon.setFrame(ns_rect(Rect::new(
                space::S16,
                (COMMAND_INPUT_HEIGHT - size) / 2.0,
                size,
                size,
            )));
        }
        let field_x = space::S16 + text::TITLE.line + space::S12;
        place_label(
            &cv.field,
            field_x,
            frame.width - field_x - space::S16,
            COMMAND_INPUT_HEIGHT,
        );
        cv.separator.setHidden(items.is_empty());
        cv.separator.setFrame(ns_rect(Rect::new(
            0.0,
            COMMAND_INPUT_HEIGHT,
            frame.width,
            HAIRLINE,
        )));
        cv.results.setFrame(ns_rect(Rect::new(
            0.0,
            COMMAND_INPUT_HEIGHT + HAIRLINE,
            frame.width,
            frame.height - COMMAND_INPUT_HEIGHT - HAIRLINE,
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
            let width = frame.width - 2.0 * space::S8;
            row.root
                .setFrame(ns_rect(Rect::new(space::S8, y, width, COMMAND_ROW_HEIGHT)));
            row.root.set_fill(Fill::Result {
                selected: i == selected,
            });
            set_text(&row.title, &item.title);
            set_text(&row.subtitle, &item.subtitle);
            set_text(&row.hint, item.hint);
            row.hint.setHidden(i != selected);
            let hint_w = 100.0;
            let text_w = width - 2.0 * space::S12 - hint_w - space::S8;
            let (title_h, sub_h) = (text::BODY.line, text::SMALL.line);
            let top = ((COMMAND_ROW_HEIGHT - title_h - sub_h) / 2.0).round();
            row.title
                .setFrame(ns_rect(Rect::new(space::S12, top, text_w, title_h)));
            row.subtitle
                .setFrame(ns_rect(Rect::new(space::S12, top + title_h, text_w, sub_h)));
            row.subtitle.setHidden(item.subtitle.is_empty());
            place_label(
                &row.hint,
                width - space::S12 - hint_w,
                hint_w,
                COMMAND_ROW_HEIGHT,
            );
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

fn fill_mask() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}

fn build_row(mtm: MainThreadMarker, item: SidebarItem, rect: Rect) -> RowViews {
    let (w, h) = (rect.width, rect.height);
    let unselected = Fill::Row {
        selected: false,
        hovered: false,
    };
    match item {
        SidebarItem::Header(section) => {
            let root = Surface::new(mtm, unselected, radius::ROW);
            root.setFrame(ns_rect(rect));
            let chevron = symbol_view(mtm, "chevron.down", ICON_TINY, Weight::Medium, Color::Ink3);
            let box_ = space::S16;
            chevron.setFrame(ns_rect(Rect::new(space::S8, (h - box_) / 2.0, box_, box_)));
            root.addSubview(&chevron);
            // Group headers: caption, sentence case, ink-3. Never all caps.
            let name = label(mtm, section.name(), text::CAPTION, Face::Ui, Color::Ink3);
            let name_x = space::S8 + box_ + space::S8;
            place_label(&name, name_x, w - name_x - space::S48, h);
            name.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&name);
            let count = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
            count.setAlignment(objc2_app_kit::NSTextAlignment::Right);
            place_label(&count, w - space::S8 - space::S32, space::S32, h);
            count.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            root.addSubview(&count);
            RowViews {
                root,
                badge: None,
                letter: None,
                favicon: None,
                title: None,
                close: None,
                spinner: None,
                emphasis: std::cell::Cell::new(false),
                chevron: Some((chevron, std::cell::Cell::new("chevron.down"))),
                count: Some(count),
                status: None,
                pulse: None,
            }
        }
        SidebarItem::Tab(_) => {
            let root = Surface::new(mtm, unselected, radius::ROW);
            root.setFrame(ns_rect(rect));
            let size = ROW_BADGE;
            let badge_frame = Rect::new(space::S8, (h - size) / 2.0, size, size);
            let badge = Surface::new(mtm, Fill::Badge, BADGE_RADIUS);
            badge.setFrame(ns_rect(badge_frame));
            let letter = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink);
            center_text(&letter);
            place_label(&letter, 0.0, size, size);
            badge.addSubview(&letter);
            let favicon = NSImageView::initWithFrame(
                NSImageView::alloc(mtm),
                ns_rect(Rect::new(0.0, 0.0, size, size)),
            );
            favicon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            favicon.setHidden(true);
            badge.addSubview(&favicon);
            root.addSubview(&badge);

            let spinner =
                NSProgressIndicator::initWithFrame(NSProgressIndicator::alloc(mtm), NSRect::ZERO);
            spinner.setStyle(NSProgressIndicatorStyle::Spinning);
            spinner.setControlSize(NSControlSize::Small);
            spinner.setIndeterminate(true);
            spinner.setDisplayedWhenStopped(false);
            spinner.setFrame(ns_rect(badge_frame));
            spinner.setHidden(true);
            root.addSubview(&spinner);

            let title_x = space::S8 + ROW_BADGE + space::S8;
            let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
            place_label(&title, title_x, w - title_x - CLOSE_BUTTON - space::S8, h);
            title.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&title);

            let close = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
            close.setFrame(ns_rect(Rect::new(
                w - CLOSE_BUTTON - space::S8,
                (h - CLOSE_BUTTON) / 2.0,
                CLOSE_BUTTON,
                CLOSE_BUTTON,
            )));
            close.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            let icon = symbol_view(mtm, "xmark", ICON_TINY, Weight::Medium, Color::Ink2);
            icon.setFrame(ns_rect(Rect::new(0.0, 0.0, CLOSE_BUTTON, CLOSE_BUTTON)));
            close.addSubview(&icon);
            close.setHidden(true);
            root.addSubview(&close);

            // Agent tabs: the agent's name or state at the right, in mono, the
            // agent's voice, with a status dot that breathes while it works.
            let status = label(mtm, "", text::CAPTION, Face::Mono, Color::Ink3);
            status.setAlignment(objc2_app_kit::NSTextAlignment::Right);
            place_label(&status, w - space::S8 - STATUS_WIDTH, STATUS_WIDTH, h);
            status.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            status.setHidden(true);
            root.addSubview(&status);
            let pulse_dot = Surface::new(mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
            pulse_dot.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            pulse_dot.setHidden(true);
            root.addSubview(&pulse_dot);
            RowViews {
                root,
                badge: Some(badge),
                letter: Some(letter),
                favicon: Some((favicon, RefCell::new(None))),
                title: Some(title),
                close: Some(close),
                spinner: Some(spinner),
                emphasis: std::cell::Cell::new(false),
                chevron: None,
                count: None,
                status: Some(status),
                pulse: Some(pulse_dot),
            }
        }
        SidebarItem::NewTab => {
            let root = Surface::new(mtm, unselected, radius::ROW);
            root.setFrame(ns_rect(rect));
            let icon = symbol_view(mtm, "plus", text::SMALL.size, Weight::Medium, Color::Ink2);
            icon.setFrame(ns_rect(Rect::new(
                space::S8,
                (h - ROW_BADGE) / 2.0,
                ROW_BADGE,
                ROW_BADGE,
            )));
            root.addSubview(&icon);
            let title_x = space::S8 + ROW_BADGE + space::S8;
            let title = label(mtm, "New tab", text::BODY, Face::Ui, Color::Ink2);
            place_label(&title, title_x, w - title_x, h);
            title.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&title);
            RowViews {
                root,
                badge: None,
                letter: None,
                favicon: None,
                title: None,
                close: None,
                spinner: None,
                emphasis: std::cell::Cell::new(false),
                chevron: None,
                count: None,
                status: None,
                pulse: None,
            }
        }
    }
}

/// The toolbar buttons, in [`ToolbarButton::ALL`] order.
fn build_tools(mtm: MainThreadMarker, parent: &NSView) -> Vec<(ToolbarButton, ToolViews)> {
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
fn build_address(mtm: MainThreadMarker, parent: &NSView) -> AddressViews {
    let root = Surface::new(mtm, Fill::Address { hovered: false }, ADDRESS_RADIUS);
    let icon = symbol_view(mtm, "", text::CAPTION.size, Weight::Medium, Color::Ink3);
    root.addSubview(&icon);
    let text = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
    root.addSubview(&text);
    parent.addSubview(&root);
    AddressViews {
        root,
        icon,
        symbol: std::cell::Cell::new(""),
        text,
    }
}

/// The control pill over an agent's page. Hidden until an agent's tab shows.
fn build_pill(mtm: MainThreadMarker, controller: &ChromeController, root: &NSView) -> PillViews {
    let host = EventView::new(mtm, Source::Pill, true, false);
    host.set_handler(handler(controller));
    host.setHidden(true);
    // A floating sheet. The accent shows only in its dot and outline; the
    // message is a status line, so it is mono; the action is yours, so it is ink.
    let body = Surface::new(mtm, Fill::Sheet, radius::CONTROL);
    body.set_shadow(true);
    host.addSubview(&body);
    let dot = Surface::new(mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
    body.addSubview(&dot);
    let message = label(mtm, "", text::SMALL, Face::Mono, Color::Ink);
    body.addSubview(&message);
    let action_style = TypeStyle {
        weight: Weight::Medium,
        ..text::SMALL
    };
    let action = label(mtm, "", action_style, Face::Ui, Color::Ink);
    body.addSubview(&action);
    root.addSubview(&host);
    PillViews {
        host,
        body,
        dot,
        message,
        action,
    }
}

/// The tandem brand: two overlapping circles, one solid and one open, then the wordmark.
fn build_brand(mtm: MainThreadMarker, parent: &NSView) -> Retained<Surface> {
    let brand = Surface::new(mtm, Fill::Clear, 0.0);
    // The mark is drawn in ink, never the accent: you solid, your agent open.
    let size = space::S12;
    let y = space::S4;
    let ring = Surface::new(mtm, Fill::Mark { solid: false }, size / 2.0);
    ring.setFrame(ns_rect(Rect::new(space::S8, y, size, size)));
    let dot = Surface::new(mtm, Fill::Mark { solid: true }, size / 2.0);
    dot.setFrame(ns_rect(Rect::new(0.0, y, size, size)));
    brand.addSubview(&ring);
    brand.addSubview(&dot);
    let style = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let word = label(mtm, "tandem", style, Face::Ui, Color::Ink);
    // Clear space of at least half the mark's height between mark and wordmark.
    let word_x = space::S8 + size + space::S8;
    place_label(&word, word_x, 64.0, 20.0);
    brand.addSubview(&word);
    brand.setToolTip(Some(&NSString::from_str("tandem")));
    parent.addSubview(&brand);
    brand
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

    // Paper, not glass: a flat sheet, no blur.
    let panel = Surface::new(mtm, Fill::Sheet, COMMAND_RADIUS);
    panel.set_clips(true);
    host.addSubview(&panel);
    let body = Surface::new(mtm, Fill::Clear, 0.0);
    body.setAutoresizingMask(fill_mask());
    panel.addSubview(&body);

    let icon = symbol_view(
        mtm,
        "magnifyingglass",
        text::TITLE.size,
        Weight::Medium,
        Color::Ink2,
    );
    body.addSubview(&icon);
    let icon = Some(icon);

    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setFont(Some(&font(mtm, text::TITLE, Face::Ui)));
    field.setTextColor(Some(&color(Color::Ink)));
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
            let root = Surface::new(mtm, Fill::Result { selected: false }, radius::ROW);
            let title_style = TypeStyle {
                weight: Weight::Medium,
                ..text::BODY
            };
            let title = label(mtm, "", title_style, Face::Ui, Color::Ink);
            let subtitle = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
            let hint = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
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
    window.setBackgroundColor(Some(&color(Color::Paper)));
    window.setDelegate(Some(ProtocolObject::from_ref(controller)));

    let root = EventView::new(mtm, Source::Root, false, true);
    root.set_handler(handler(controller));
    root.track_pointer();

    // Paper, not glass: the window is flat warm paper, with no vibrancy.
    let backdrop = Surface::new(mtm, Fill::Paper, 0.0);
    root.addSubview(&backdrop);

    let card = Surface::new(mtm, Fill::Page, layout::CONTENT_RADIUS);
    root.addSubview(&card);
    let clip = Surface::new(mtm, Fill::Page, layout::CONTENT_RADIUS);
    clip.set_clips(true);
    clip.setAutoresizingMask(fill_mask());
    card.addSubview(&clip);
    let empty = label(
        mtm,
        "No tabs yet. Press \u{2318}T to open one.",
        text::BODY,
        Face::Ui,
        Color::Ink3,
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
    let sidebar_bg = Surface::new(mtm, Fill::Paper, 0.0);
    sidebar_host.addSubview(&sidebar_bg);
    let sidebar = EventView::new(mtm, Source::Sidebar, true, false);
    sidebar.set_handler(handler(controller));
    sidebar.track_pointer();
    sidebar_bg.addSubview(&sidebar);
    let pages_clip = Surface::new(mtm, Fill::Clear, 0.0);
    pages_clip.set_clips(true);
    sidebar.addSubview(&pages_clip);
    let tools = build_tools(mtm, &sidebar);
    let address = build_address(mtm, &sidebar);
    let brand = build_brand(mtm, &sidebar);

    let pill = build_pill(mtm, controller, &root);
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
        sidebar_bg,
        sidebar,
        pages_clip,
        pages: HashMap::new(),
        tools,
        address,
        brand,
        pill,
        dots: Vec::new(),
        command,
        mounted: None,
    }
}
