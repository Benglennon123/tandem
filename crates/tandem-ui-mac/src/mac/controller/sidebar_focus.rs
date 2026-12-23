//! Keyboard focus in the sidebar. F6 brings the keys in, onto the active tab,
//! and an `ink` ring shows where they are. The keys act through the same click
//! a pointer makes, so nothing here decides what a row does. The rules are
//! `model::sidebar_focus`.

use objc2_app_kit::{NSEvent, NSEventModifierFlags};

use super::glance::keys::{KeyMonitor, monitor};
use super::*;
use crate::mac::views::PressAt;
use crate::model::sidebar_focus::{FocusKey, Held, SidebarFocus, focus_key, focus_order};
use crate::tokens::FOCUS_RING;

/// Where the keys are in the sidebar, and the monitor that hears them.
pub(super) struct FocusKeys {
    controller: Weak<ChromeController>,
    ring: SidebarFocus,
    /// The items the ring walked last render, to settle it after a change.
    order: Vec<SidebarItem>,
    /// Watches keys while the sidebar has them.
    watch: Option<KeyMonitor>,
    /// The sidebar was hidden and peeks only for the keys.
    peeked: bool,
}

impl FocusKeys {
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            controller: Weak::from(controller),
            ring: SidebarFocus::default(),
            order: Vec::new(),
            watch: None,
            peeked: false,
        }
    }

    /// The item under the ring, if the sidebar has the keys.
    pub(super) fn at(&self) -> Option<SidebarItem> {
        self.ring.at()
    }
}

/// What a key asks for once the state is free again: a click on a row.
pub(super) struct FocusClick {
    view: Retained<Surface>,
    at: PressAt,
    secondary: bool,
}

impl FocusClick {
    /// Clicks, as the pointer would. Runs outside the state, as the click
    /// goes through the sidebar's own event handler.
    fn run(self) {
        let point = self.view.press_point(self.at);
        crate::mac::access::click(&self.view, point, self.secondary);
    }
}

/// Starts hearing keys for the sidebar in `controller`'s window.
fn watch(controller: &Weak<ChromeController>) -> Option<KeyMonitor> {
    let controller = controller.clone();
    let monitor = monitor(move |ev, press| {
        let flags = ev.modifierFlags();
        let held = Held {
            shift: flags.contains(NSEventModifierFlags::Shift),
            control: flags.contains(NSEventModifierFlags::Control),
            option: flags.contains(NSEventModifierFlags::Option),
            command: press.command,
        };
        let Some(key) = focus_key(press.code, held) else {
            return false;
        };
        let Some(c) = controller.load() else {
            return false;
        };
        let Some((taken, click)) = c.with_state(|s| s.sidebar_focus_key(ev, key)) else {
            return false;
        };
        if let Some(click) = click {
            click.run();
            c.flush_requests();
            c.show_tab_menu();
            // Showing a tab focuses its page. The keys stay in the sidebar.
            c.with_state(State::hold_sidebar_keys);
        }
        taken
    });
    if monitor.is_none() {
        tracing::warn!("cannot watch keys for the sidebar");
    }
    monitor
}

impl State {
    /// F6: moves the keys into the sidebar, onto the active tab, or back to the page.
    pub(super) fn toggle_sidebar_focus(&mut self) {
        if self.focus.ring.is_on() {
            self.leave_sidebar_focus();
            return;
        }
        if self.sidebar.is_compact() && !self.sidebar.is_peeking() {
            self.focus.peeked = self.sidebar.set_peeking(true);
            self.render(0.0);
        }
        let order = self.focus_items();
        let active = self.browser.active_space().active().map(|t| {
            if self.browser.is_essential(t) {
                SidebarItem::Essential(t)
            } else {
                SidebarItem::Tab(t)
            }
        });
        if !self.focus.ring.start(&order, active) {
            return;
        }
        self.focus.order = order;
        self.focus.watch = watch(&self.focus.controller);
        // The sidebar holds the keys, so a click in the page takes them back.
        self.ui.sidebar.set_takes_keys(true);
        self.ui.window.makeFirstResponder(Some(&self.ui.sidebar));
        tracing::debug!("keys in the sidebar");
        self.update_fills();
    }

    /// Takes the keys back after a click the ring made, if it is still on.
    fn hold_sidebar_keys(&mut self) {
        if self.focus.ring.is_on() {
            self.ui.window.makeFirstResponder(Some(&self.ui.sidebar));
            self.update_fills();
        }
    }

    /// Gives the keys back to the page and hides the ring.
    pub(super) fn leave_sidebar_focus(&mut self) {
        if !self.focus.ring.is_on() {
            return;
        }
        self.focus.ring.stop();
        self.focus.watch = None;
        if std::mem::take(&mut self.focus.peeked) {
            self.sidebar.set_peeking(false);
        }
        let holding = self
            .ui
            .window
            .firstResponder()
            .is_some_and(|r| std::ptr::addr_eq(&*r, &*self.ui.sidebar));
        self.ui.sidebar.set_takes_keys(false);
        if holding && let Some(tab) = self.browser.active_tab().map(|t| t.id) {
            self.content.focus_page(tab);
        }
        tracing::debug!("keys back to the page");
        self.render(0.0);
    }

    /// The items the ring walks in the active space, top to bottom, or left to
    /// right in the tab strip.
    fn focus_items(&self) -> Vec<SidebarItem> {
        let (width, _) = self.sidebar_size();
        let bar = self.bar_if_top();
        let layout = self.space_layout(self.browser.active_space(), width, bar.as_ref());
        focus_order(&layout.reading_order())
    }

    /// Keeps the ring on a real item after the rows changed. Runs on render.
    pub(super) fn settle_sidebar_focus(&mut self) {
        if !self.focus.ring.is_on() {
            return;
        }
        let order = self.focus_items();
        self.focus.ring.settle(&self.focus.order, &order);
        self.focus.order = order;
        if !self.focus.ring.is_on() {
            self.focus.watch = None;
        }
    }

    /// Runs a key while the sidebar has the keys. Returns whether the key was
    /// taken, and a click to make once the state is free.
    fn sidebar_focus_key(&mut self, event: &NSEvent, key: FocusKey) -> (bool, Option<FocusClick>) {
        let ours = event.window(self.mtm).is_some_and(|w| w == self.ui.window);
        let Some(at) = self.focus.ring.at() else {
            return (false, None);
        };
        if !ours {
            return (false, None);
        }
        // Something else took the keys: a click in the page, the command bar, a
        // card. The ring goes, and the key goes on to whatever has them.
        let holding = self
            .ui
            .window
            .firstResponder()
            .is_some_and(|r| std::ptr::addr_eq(&*r, &*self.ui.sidebar));
        if !holding || self.command.is_open() {
            self.leave_sidebar_focus();
            return (false, None);
        }
        let order = self.focus_items();
        let key = if self.on_top() {
            let folded = match at {
                SidebarItem::Folder(f) => {
                    let space = self.browser.active_space();
                    space.folder(f).map(crate::model::Folder::is_collapsed)
                }
                _ => None,
            };
            key.across(folded)
        } else {
            key
        };
        match key {
            FocusKey::Up | FocusKey::Down | FocusKey::First | FocusKey::Last => {
                if self.focus.ring.step(&order, key) {
                    self.focus.order = order;
                    self.update_fills();
                    self.reveal_focused();
                }
                (true, None)
            }
            FocusKey::Leave => {
                self.leave_sidebar_focus();
                (true, None)
            }
            FocusKey::Close => match at {
                SidebarItem::Tab(tab) | SidebarItem::Essential(tab) => {
                    self.close_tab(tab);
                    self.render(ROWS_DURATION);
                    (true, None)
                }
                _ => (true, None),
            },
            FocusKey::Fold | FocusKey::Unfold => {
                let SidebarItem::Folder(folder) = at else {
                    return (true, None);
                };
                let collapsed = self
                    .browser
                    .active_space()
                    .folder(folder)
                    .is_some_and(|f| f.is_collapsed());
                let wants = key == FocusKey::Fold;
                (
                    true,
                    (collapsed != wants)
                        .then(|| self.focus_click(at, false))
                        .flatten(),
                )
            }
            FocusKey::Open => (true, self.focus_click(at, false)),
            FocusKey::Menu => (true, self.focus_click(at, true)),
        }
    }

    /// A click on `item`'s row or tile, as the pointer would make it.
    fn focus_click(&self, item: SidebarItem, secondary: bool) -> Option<FocusClick> {
        let view = match item {
            SidebarItem::Essential(t) => self.ui.tiles.get(&t).map(|t| t.root.clone()),
            _ => self.active_row(item).map(|r| r.root.clone()),
        }?;
        Some(FocusClick {
            view,
            at: PressAt::Middle,
            secondary,
        })
    }

    /// Scrolls the tab list so the focused row shows.
    fn reveal_focused(&mut self) {
        if let Some(item) = self.focus.ring.at() {
            self.reveal_row(item);
        }
    }

    /// The ring on `item`, if the keys rest there, else `fallback`.
    pub(super) fn focus_outline(
        &self,
        item: SidebarItem,
        fallback: Option<Outline>,
    ) -> Option<Outline> {
        if self.focus.at() == Some(item) {
            return Some(Outline {
                color: Color::Ink,
                width: FOCUS_RING,
            });
        }
        fallback
    }
}
