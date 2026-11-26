//! The tab row's context menu, and the tab actions it shares with shortcuts.
//!
//! A right click or Control click on a row asks for the menu. The state only
//! notes the request: the menu runs its own event loop, so it pops up from
//! [`ChromeController::show_tab_menu`] once the state is free. Picking an entry
//! comes back through `performTabAction:` and [`State::menu_action`].

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use objc2_foundation::{NSPoint, NSString};
use tandem_core::TabId;

use super::{ChromeController, ROWS_DURATION, State};
use crate::model::tab_menu::{MenuEntry, TabAction, tab_menu};

/// A context menu asked for, waiting for the state to be free.
#[derive(Debug, Clone, Copy)]
pub(super) struct MenuRequest {
    tab: TabId,
    x: f64,
    y: f64,
}

impl State {
    /// Asks for the context menu of `tab` at a point in the sidebar.
    pub(super) fn request_tab_menu(&mut self, tab: TabId, x: f64, y: f64) {
        self.menu.request = Some(MenuRequest { tab, x, y });
    }

    /// Runs a tab action picked from the context menu.
    pub(super) fn menu_action(&mut self, action: TabAction) {
        if let Some(tab) = self.menu.tab.take() {
            self.tab_action(tab, action);
            self.render(ROWS_DURATION);
        }
    }

    /// Does one tab action. The caller renders.
    pub(super) fn tab_action(&mut self, tab: TabId, action: TabAction) {
        tracing::info!(%tab, ?action, "tab action");
        match action {
            TabAction::Duplicate => {
                let _ = self.browser.duplicate(tab);
            }
            TabAction::MoveToSpace(index) => {
                if let Some(space) = self.browser.spaces().get(index).map(|s| s.id()) {
                    let _ = self.browser.move_to_space(tab, space);
                }
            }
            TabAction::Pin | TabAction::Unpin => {
                let _ = self.browser.set_pinned(tab, action == TabAction::Pin);
            }
            TabAction::BackToPinned => self.back_to_pinned(tab),
            TabAction::ReplacePinned => {
                let _ = self.browser.replace_pinned(tab);
            }
            TabAction::CloseBelow => {
                let tabs = self.browser.tabs_below(tab);
                self.close_many(&tabs);
            }
            TabAction::CloseOthers => {
                let tabs = self.browser.other_tabs(tab);
                self.close_many(&tabs);
            }
            TabAction::Close => self.close_tab(tab),
            TabAction::Remove => {
                if self.browser.close(tab).is_ok() {
                    self.drop_page(tab);
                }
            }
        }
    }

    /// Closes tabs as one batch, so one "Reopen closed tab" brings them all back.
    pub(super) fn close_many(&mut self, tabs: &[TabId]) {
        for tab in self.browser.close_many(tabs) {
            self.drop_page(tab);
        }
    }

    /// Takes a pinned tab back to the page it was pinned on.
    pub(super) fn back_to_pinned(&mut self, tab: TabId) {
        if self.browser.back_to_pinned(tab) == Ok(true)
            && self.tab_views.contains_key(&tab)
            && let Some(t) = self.browser.tab(tab)
        {
            // A tab with no page yet loads its URL when it is first shown.
            self.content.navigate(t);
        }
    }
}

/// The context menu's own state in [`State`].
#[derive(Debug, Default)]
pub(super) struct TabMenu {
    /// A menu asked for and not yet shown.
    request: Option<MenuRequest>,
    /// The tab the open menu belongs to.
    tab: Option<TabId>,
}

impl ChromeController {
    /// Pops up the context menu asked for during the last event, if any. Call only
    /// when the state is not borrowed: the menu runs its own event loop, and the
    /// entry picked calls straight back in.
    pub(super) fn show_tab_menu(&self) {
        let Some((menu, at, view)) = self
            .with_state(|s| {
                let request = s.menu.request.take()?;
                let entries = tab_menu(&s.browser, request.tab);
                if entries.is_empty() {
                    return None;
                }
                s.menu.tab = Some(request.tab);
                let menu = build_menu(s.mtm, &entries, self);
                Some((
                    menu,
                    NSPoint::new(request.x, request.y),
                    s.ui.sidebar.clone(),
                ))
            })
            .flatten()
        else {
            return;
        };
        menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(&view));
        // Dismissed without a pick: forget the tab.
        self.with_state(|s| s.menu.tab = None);
        self.flush_requests();
    }
}

/// Builds an `NSMenu` whose entries send `performTabAction:` to `target`.
fn build_menu(
    mtm: MainThreadMarker,
    entries: &[MenuEntry],
    target: &AnyObject,
) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(""));
    // Entries say themselves whether they are enabled.
    menu.setAutoenablesItems(false);
    for entry in entries {
        let item = match entry {
            MenuEntry::Separator => NSMenuItem::separatorItem(mtm),
            MenuEntry::Item {
                title,
                action,
                enabled,
            } => {
                // SAFETY: the controller implements performTabAction:, which takes
                // one object argument.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(title),
                        Some(sel!(performTabAction:)),
                        &NSString::from_str(""),
                    )
                };
                item.setTag(action.tag());
                item.setEnabled(*enabled);
                // SAFETY: the target is the controller, which outlives the menu.
                unsafe { item.setTarget(Some(target)) };
                item
            }
            MenuEntry::Submenu { title, entries } => {
                // SAFETY: a nil action is allowed for an item that only holds a submenu.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(title),
                        None,
                        &NSString::from_str(""),
                    )
                };
                item.setSubmenu(Some(&build_menu(mtm, entries, target)));
                item
            }
        };
        menu.addItem(&item);
    }
    menu
}
