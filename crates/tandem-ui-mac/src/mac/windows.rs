//! Many browser windows, normal and private.
//!
//! [`BrowserWindows`] owns every [`BrowserChrome`], remembers which window the human
//! used last, and routes what crosses windows: new windows, tabs dragged from one
//! window to another, and agent tabs. Each window keeps its own model and views.
//! See ADR 0010.
//!
//! Window controllers never call in here while their state is borrowed. They queue a
//! [`WindowRequest`] and flush it afterwards. This module in turn never holds its own
//! borrow across an AppKit call, because AppKit sends window notifications, such as
//! "became key", synchronously.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSMenuItem, NSWindow};
use objc2_foundation::{NSObject, NSPoint};
use tandem_core::TabId;

use super::timing::Timed;
use super::{BrowserChrome, ContentSource, menu};
use crate::model::{Browser, Command, WindowId, WindowKind, WindowList};

/// What a window asks of the coordinator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum WindowRequest {
    /// Open a new window of this kind.
    Open(WindowKind),
    /// The window became key.
    Focused,
    /// The window is closing.
    Closed,
    /// A tab was dropped outside its window, at a point in screen coordinates.
    MoveTab {
        /// The dragged tab.
        tab: TabId,
        /// Where the pointer was let go.
        at: (f64, f64),
    },
}

/// Receives one window's requests.
pub(crate) type Hook = Rc<dyn Fn(WindowRequest)>;

/// Makes the content source for a new window. Private windows should get a source
/// whose pages share one in-memory session.
pub type ContentFactory = Box<dyn FnMut(WindowKind) -> Box<dyn ContentSource>>;

/// Runs on each new window before it shows.
type OnOpen = Rc<dyn Fn(&BrowserChrome)>;

/// Name of the one space a private window has.
const PRIVATE_SPACE: &str = "Private";

struct Inner {
    list: WindowList,
    chromes: HashMap<WindowId, Rc<BrowserChrome>>,
    factory: ContentFactory,
    first_space: String,
    /// Runs on every new window before it shows, so the app can apply settings.
    on_open: Vec<OnOpen>,
    /// Closed windows, kept until the next window opens. A window must not be
    /// released while AppKit is still inside its `close`.
    closing: Vec<Rc<BrowserChrome>>,
}

struct Shared {
    mtm: MainThreadMarker,
    inner: RefCell<Inner>,
    target: RefCell<Option<Retained<WindowTarget>>>,
}

/// Every browser window in the app. Create one on the main thread, after
/// `NSApplication` exists, and keep it alive while the app runs.
pub struct BrowserWindows {
    shared: Rc<Shared>,
}

impl BrowserWindows {
    /// Creates the coordinator. No window opens until [`BrowserWindows::open_window`].
    /// Normal windows start with one space named `first_space`.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, first_space: &str, factory: ContentFactory) -> Self {
        let shared = Rc::new(Shared {
            mtm,
            inner: RefCell::new(Inner {
                list: WindowList::new(),
                chromes: HashMap::new(),
                factory,
                first_space: first_space.to_owned(),
                on_open: Vec::new(),
                closing: Vec::new(),
            }),
            target: RefCell::new(None),
        });
        let target = WindowTarget::new(mtm, Rc::downgrade(&shared));
        *shared.target.borrow_mut() = Some(target);
        Self { shared }
    }

    /// Installs the menu bar. Window commands open windows. Every other command goes
    /// to the window the human used last.
    pub fn install_menu(&self, app: &NSApplication) {
        let Some(target) = self.shared.target.borrow().clone() else {
            return;
        };
        app.setMainMenu(Some(&menu::main_menu(self.shared.mtm, &target)));
    }

    /// Opens a window in front, on `url` if given. Otherwise the command bar opens so
    /// the human can type where to go.
    pub fn open_window(&self, kind: WindowKind, url: Option<&str>) -> Option<WindowId> {
        open_window(&self.shared, kind, url, true)
    }

    /// Opens a normal window in front on a given model, such as a restored session.
    pub fn open_with(&self, browser: Browser) -> Option<Rc<BrowserChrome>> {
        let id = open_model(&self.shared, WindowKind::Normal, browser, None, true)?;
        chrome_of(&self.shared, id)
    }

    /// Runs `f` on the window that holds `tab`.
    pub fn with_tab<R>(&self, tab: TabId, f: impl FnOnce(&BrowserChrome) -> R) -> Option<R> {
        let chrome = chrome_for_tab(&self.shared, tab)?;
        Some(f(&chrome))
    }

    /// The kind of window that holds `tab`.
    #[must_use]
    pub fn kind_of_tab(&self, tab: TabId) -> Option<WindowKind> {
        self.with_tab(tab, BrowserChrome::kind)
    }

    /// Opens an agent's tab, under the broker's ID, in the most recently focused normal
    /// window. Never in a private one. With only private windows open, a normal window
    /// opens behind them. False if no window could hold it.
    pub fn open_agent_tab(&self, tab: TabId, agent: &str, url: &str) -> bool {
        let target = {
            let inner = self.shared.inner.borrow();
            inner
                .list
                .agent_target()
                .and_then(|id| inner.chromes.get(&id).cloned())
        };
        let chrome = match target {
            Some(chrome) => Some(chrome),
            None => open_window(&self.shared, WindowKind::Normal, None, false)
                .and_then(|id| chrome_of(&self.shared, id)),
        };
        chrome.is_some_and(|chrome| chrome.open_agent_tab(tab, agent, url))
    }

    /// The normal window the human used last, for links from outside tandem.
    #[must_use]
    pub fn most_recent_normal(&self) -> Option<Rc<BrowserChrome>> {
        let inner = self.shared.inner.borrow();
        inner
            .list
            .most_recent_of(WindowKind::Normal)
            .and_then(|id| inner.chromes.get(&id).cloned())
    }

    /// Runs `f` on every window that opens from now on, before it shows. Each call
    /// adds a hook. Hooks run in the order they were added.
    pub fn on_open(&self, f: impl Fn(&BrowserChrome) + 'static) {
        self.shared.inner.borrow_mut().on_open.push(Rc::new(f));
    }

    /// Runs `f` on every open window.
    pub fn each(&self, mut f: impl FnMut(&BrowserChrome)) {
        let all: Vec<Rc<BrowserChrome>> = self
            .shared
            .inner
            .borrow()
            .chromes
            .values()
            .cloned()
            .collect();
        for chrome in &all {
            f(chrome);
        }
    }

    /// The window the human used last.
    #[must_use]
    pub fn most_recent(&self) -> Option<Rc<BrowserChrome>> {
        most_recent(&self.shared)
    }

    /// Number of open windows of a kind.
    #[must_use]
    pub fn count(&self, kind: WindowKind) -> usize {
        self.shared.inner.borrow().list.count(kind)
    }
}

fn chrome_of(shared: &Shared, id: WindowId) -> Option<Rc<BrowserChrome>> {
    shared.inner.borrow().chromes.get(&id).cloned()
}

fn most_recent(shared: &Shared) -> Option<Rc<BrowserChrome>> {
    let inner = shared.inner.borrow();
    inner
        .list
        .most_recent()
        .and_then(|id| inner.chromes.get(&id).cloned())
}

fn chrome_for_tab(shared: &Shared, tab: TabId) -> Option<Rc<BrowserChrome>> {
    let all: Vec<Rc<BrowserChrome>> = shared.inner.borrow().chromes.values().cloned().collect();
    all.into_iter().find(|c| c.has_tab(tab))
}

/// The browser model a new window starts with. Normal windows copy the space names
/// of the last normal window, so spaces feel the same everywhere. Their tabs stay put.
fn starting_model(shared: &Shared, kind: WindowKind) -> Browser {
    if kind.is_private() {
        return Browser::new(PRIVATE_SPACE);
    }
    let (template, first) = {
        let inner = shared.inner.borrow();
        let template = inner
            .list
            .most_recent_of(WindowKind::Normal)
            .and_then(|id| inner.chromes.get(&id).cloned());
        (template, inner.first_space.clone())
    };
    let names: Vec<String> = template.and_then(|c| c.space_names()).unwrap_or_default();
    let mut names = names.into_iter();
    let mut browser = Browser::new(names.next().unwrap_or(first));
    for name in names {
        browser.add_space(name);
    }
    browser
}

fn open_window(
    shared: &Rc<Shared>,
    kind: WindowKind,
    url: Option<&str>,
    front: bool,
) -> Option<WindowId> {
    let browser = starting_model(shared, kind);
    open_model(shared, kind, browser, url, front)
}

fn open_model(
    shared: &Rc<Shared>,
    kind: WindowKind,
    browser: Browser,
    url: Option<&str>,
    front: bool,
) -> Option<WindowId> {
    let empty = browser.tabs().next().is_none();
    let (id, content, dead, previous) = {
        let mut inner = shared.inner.borrow_mut();
        let previous = inner
            .list
            .most_recent()
            .and_then(|w| inner.chromes.get(&w).and_then(|c| c.window()));
        let content = (inner.factory)(kind);
        let id = inner.list.add(kind);
        let dead = std::mem::take(&mut inner.closing);
        (id, content, dead, previous)
    };
    drop(dead);

    let chrome = Rc::new(Timed::quiet("window build", || {
        BrowserChrome::new(shared.mtm, browser, content)
    }));
    let weak = Rc::downgrade(shared);
    let hook: Hook = Rc::new(move |request| {
        if let Some(shared) = weak.upgrade() {
            handle(&shared, id, request);
        }
    });
    chrome.link(kind, hook);
    let hooks = shared.inner.borrow().on_open.clone();
    for hook in hooks {
        hook(&chrome);
    }
    match (chrome.window(), previous) {
        (Some(window), Some(previous)) => cascade(&window, &previous),
        (Some(window), None) if !kind.is_private() => {
            super::window_frame::place_first_window(shared.mtm, &window);
        }
        _ => {}
    }
    match url {
        Some(url) => {
            chrome.open_tab(url);
        }
        None if front && empty => chrome.perform(Command::NewTab),
        None => {}
    }
    shared
        .inner
        .borrow_mut()
        .chromes
        .insert(id, Rc::clone(&chrome));
    if front {
        Timed::quiet("window show", || chrome.show());
    } else if let Some(window) = chrome.window() {
        window.orderBack(None);
        // Keep the human's window first for the next agent and command.
        let mut inner = shared.inner.borrow_mut();
        let order: Vec<WindowId> = inner.list.ids().skip(1).collect();
        for other in order.into_iter().rev() {
            inner.list.focus(other);
        }
    }
    tracing::info!(?id, ?kind, "window opened");
    Some(id)
}

/// Places a new window down and to the right of the previous one.
fn cascade(window: &NSWindow, previous: &NSWindow) {
    let f = previous.frame();
    let top_left = NSPoint::new(f.origin.x, f.origin.y + f.size.height);
    let next = window.cascadeTopLeftFromPoint(top_left);
    window.setFrameTopLeftPoint(next);
}

fn handle(shared: &Rc<Shared>, id: WindowId, request: WindowRequest) {
    match request {
        WindowRequest::Open(kind) => {
            open_window(shared, kind, None, true);
        }
        WindowRequest::Focused => shared.inner.borrow_mut().list.focus(id),
        WindowRequest::Closed => close_window(shared, id),
        WindowRequest::MoveTab { tab, at } => move_tab(shared, id, tab, at),
    }
}

fn close_window(shared: &Shared, id: WindowId) {
    let (chrome, empty) = {
        let mut inner = shared.inner.borrow_mut();
        inner.list.remove(id);
        let chrome = inner.chromes.remove(&id);
        (chrome, inner.list.is_empty())
    };
    let Some(chrome) = chrome else { return };
    let kind = chrome.kind();
    chrome.shut_down();
    shared.inner.borrow_mut().closing.push(chrome);
    tracing::info!(?id, ?kind, "window closed");
    if empty {
        NSApplication::sharedApplication(shared.mtm).terminate(None);
    }
}

/// The open window under a screen point, frontmost first.
fn window_at(shared: &Shared, at: (f64, f64)) -> Option<WindowId> {
    let point = NSPoint::new(at.0, at.1);
    let number = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(point, 0, shared.mtm);
    let inner = shared.inner.borrow();
    inner.chromes.iter().find_map(|(id, chrome)| {
        let window = chrome.window()?;
        (window.windowNumber() == number && window.isVisible()).then_some(*id)
    })
}

fn move_tab(shared: &Rc<Shared>, from: WindowId, tab: TabId, at: (f64, f64)) {
    let Some(source) = chrome_of(shared, from) else {
        return;
    };
    let target = match window_at(shared, at) {
        Some(to) if to == from => return,
        Some(to) => {
            if !shared.inner.borrow().list.can_move(from, to) {
                tracing::info!(%tab, "tabs stay out of windows of the other kind");
                return;
            }
            chrome_of(shared, to)
        }
        // Dropped on the desktop: tear the tab off into its own window, unless it is
        // the window's only tab already.
        None if source.tab_count() > 1 => {
            let id = open_window(shared, source.kind(), None, false);
            let chrome = id.and_then(|id| chrome_of(shared, id));
            if let Some(window) = chrome.as_ref().and_then(|c| c.window()) {
                window.setFrameTopLeftPoint(NSPoint::new(at.0, at.1));
            }
            chrome
        }
        None => return,
    };
    let Some(target) = target else { return };
    let Some((data, view)) = source.detach_tab(tab) else {
        return;
    };
    target.adopt_tab(data, view);
    target.show();
    tracing::info!(%tab, "tab moved to another window");
    if source.tab_count() == 0
        && let Some(window) = source.window()
    {
        window.close();
    }
}

/// Instance variables of [`WindowTarget`].
struct WindowTargetIvars {
    shared: Weak<Shared>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The action matches a menu item's
    // signature, and the ivar is only touched on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemWindowTarget"]
    #[ivars = WindowTargetIvars]
    struct WindowTarget;

    impl WindowTarget {
        #[unsafe(method(performChromeCommand:))]
        fn perform_command(&self, sender: Option<&NSMenuItem>) {
            let Some(command) = sender.and_then(|s| Command::from_tag(s.tag())) else {
                return;
            };
            let Some(shared) = self.ivars().shared.upgrade() else {
                return;
            };
            match command {
                Command::NewWindow => {
                    open_window(&shared, WindowKind::Normal, None, true);
                }
                Command::NewPrivateWindow => {
                    open_window(&shared, WindowKind::Private, None, true);
                }
                other => {
                    if let Some(chrome) = most_recent(&shared) {
                        chrome.perform(other);
                    }
                }
            }
        }
    }

    impl WindowTarget {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let chrome = self.ivars().shared.upgrade().and_then(|s| most_recent(&s));
            match chrome {
                // SAFETY: the controller implements validateMenuItem:, taking a menu
                // item and returning BOOL.
                Some(chrome) => unsafe { msg_send![&*chrome.controller, validateMenuItem: item] },
                None => matches!(
                    Command::from_tag(item.tag()),
                    Some(Command::NewWindow | Command::NewPrivateWindow)
                ),
            }
        }
    }

    unsafe impl NSObjectProtocol for WindowTarget {}
);

impl WindowTarget {
    fn new(mtm: MainThreadMarker, shared: Weak<Shared>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(WindowTargetIvars { shared });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}
