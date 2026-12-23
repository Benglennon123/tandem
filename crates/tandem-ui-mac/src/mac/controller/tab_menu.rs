//! The context menus of tab rows, Essentials tiles and folder headers, and the
//! tab actions they share with shortcuts.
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
use crate::model::space_menu::{space_menu, switcher_menu};
use crate::model::strip_menu::strip_menu;
use crate::model::tab_menu::{MenuEntry, TabAction, add_site_blocking, folder_menu, tab_menu};
use crate::model::{Command, FolderId, SpaceId};

/// What a context menu belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuTarget {
    /// A tab row or an Essentials tile.
    Tab(TabId),
    /// A folder header.
    Folder(FolderId),
    /// The space header. See `profiles`.
    Space(SpaceId),
    /// The tab strip's space button: every space, then the shown one's menu.
    Spaces,
    /// The empty part of the tab strip's tab row.
    Strip,
    /// A web panel's icon. See `web_panels`.
    Panel(crate::model::web_panel::PanelId),
}

/// A context menu asked for, waiting for the state to be free.
#[derive(Debug, Clone, Copy)]
pub(super) struct MenuRequest {
    target: MenuTarget,
    x: f64,
    y: f64,
}

impl State {
    /// Asks for the context menu of `tab` at a point in the sidebar.
    pub(super) fn request_tab_menu(&mut self, tab: TabId, x: f64, y: f64) {
        self.request_menu(MenuTarget::Tab(tab), x, y);
    }

    /// Asks for the context menu of a row or folder at a point in the sidebar.
    pub(super) fn request_menu(&mut self, target: MenuTarget, x: f64, y: f64) {
        self.menu.request = Some(MenuRequest { target, x, y });
    }

    /// Runs an action picked from a context menu.
    pub(super) fn menu_action(&mut self, action: TabAction) {
        tandem_telemetry::record(tandem_telemetry::Event::TabMenuUsed {
            action: action.name(),
        });
        match self.menu.target.take() {
            Some(MenuTarget::Tab(tab)) => self.tab_action(tab, action),
            Some(MenuTarget::Folder(folder)) => self.folder_action(folder, action),
            Some(MenuTarget::Space(space)) => self.space_action(space, action),
            Some(MenuTarget::Spaces) => {
                let space = self.browser.active_space().id();
                self.space_action(space, action);
            }
            Some(MenuTarget::Strip) => self.strip_action(action),
            Some(MenuTarget::Panel(id)) => {
                self.panel_menu_action(id, action);
                return;
            }
            None => return,
        }
        self.render(ROWS_DURATION);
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
                    self.check_pages();
                }
            }
            TabAction::AddEssential => {
                let _ = self.browser.add_essential(tab, usize::MAX);
            }
            TabAction::RemoveEssential => {
                let _ = self.browser.remove_essential(tab);
            }
            TabAction::NewFolder => {
                if let Ok(Some(folder)) = self.browser.new_folder_here(&[tab], None) {
                    // Name it straight away, as Zen does. Cancel keeps "New folder".
                    self.menu.rename = Some(folder);
                }
            }
            TabAction::LeaveFolder => {
                let _ = self.browser.leave_folder(tab);
            }
            TabAction::Split | TabAction::SwapSplit | TabAction::Unsplit => {
                self.split_tab_action(tab, action);
            }
            TabAction::SiteBlocking(on) => self.site_blocking(tab, on),
            TabAction::AddPanel => self.add_panel_from(tab),
            TabAction::TakeOver
            | TabAction::HandBack
            | TabAction::KeepControl
            | TabAction::StopKeeping => {
                if let Some(next) = crate::model::agent_menu::control_for(action) {
                    self.human_sets_control(tab, next);
                }
            }
            TabAction::PanelReload
            | TabAction::PanelMobile
            | TabAction::PanelMute
            | TabAction::PanelMode
            | TabAction::PanelOpenTab
            | TabAction::PanelUnload
            | TabAction::PanelRemove
            | TabAction::RenameFolder
            | TabAction::DeleteFolderKeepTabs
            | TabAction::DeleteFolderCloseTabs
            | TabAction::PinFolder
            | TabAction::UnpinFolder
            | TabAction::RenameSpace
            | TabAction::NewSpace
            | TabAction::NewTab
            | TabAction::ReopenClosed
            | TabAction::ShowClosed
            | TabAction::Clear => {}
        }
    }

    /// Does one action from the empty tab row's menu. The caller renders.
    fn strip_action(&mut self, action: TabAction) {
        // Commands need the state free, so they run after this event.
        let command = match action {
            TabAction::NewTab => Command::NewTab,
            TabAction::ReopenClosed => Command::ReopenClosedTab,
            TabAction::ShowClosed => Command::ShowClosedTabs,
            TabAction::Clear => {
                let tabs = self.browser.clearable_tabs();
                tracing::info!(count = tabs.len(), "tabs cleared");
                self.close_many(&tabs);
                return;
            }
            _ => return,
        };
        self.deferred
            .push((command, tandem_telemetry::Via::TabMenu));
    }

    /// Does one folder action from the folder menu. The caller renders.
    fn folder_action(&mut self, folder: FolderId, action: TabAction) {
        tracing::info!(?folder, ?action, "folder action");
        match action {
            TabAction::RenameFolder => self.menu.rename = Some(folder),
            TabAction::DeleteFolderKeepTabs => {
                self.browser.delete_folder(folder, false);
            }
            TabAction::DeleteFolderCloseTabs => {
                for tab in self.browser.delete_folder(folder, true) {
                    self.drop_page(tab);
                }
                self.check_pages();
            }
            TabAction::PinFolder => self.browser.set_folder_pinned(folder, true),
            TabAction::UnpinFolder => self.browser.set_folder_pinned(folder, false),
            _ => {}
        }
    }

    /// Turns ad blocking on or off for `tab`'s site. The app remembers it and
    /// reloads the page.
    fn site_blocking(&mut self, tab: TabId, on: bool) {
        if let Some(t) = self.browser.tab(tab) {
            self.content.set_site_blocking(t, on);
        }
    }

    /// The command bar's blocking action, for the active tab.
    pub(super) fn active_site_blocking(&mut self, on: bool) {
        if let Some(tab) = self.browser.active_tab().map(|t| t.id) {
            self.site_blocking(tab, on);
        }
    }

    /// Takes a pinned tab back to the page it was pinned on.
    pub(super) fn back_to_pinned(&mut self, tab: TabId) {
        if self.browser.back_to_pinned(tab) == Ok(true)
            && self.tab_views.contains(tab)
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
    /// What the open menu belongs to.
    target: Option<MenuTarget>,
    /// A folder to ask a new name for, once the state is free. See `folders`.
    pub(super) rename: Option<FolderId>,
}

impl ChromeController {
    /// Pops up the context menu asked for during the last event, if any. Call only
    /// when the state is not borrowed: the menu runs its own event loop, and the
    /// entry picked calls straight back in.
    pub(super) fn show_tab_menu(&self) {
        let Some((menu, at, view)) = self
            .with_state(|s| {
                let request = s.menu.request.take()?;
                let entries = match request.target {
                    MenuTarget::Tab(tab) => {
                        let mut entries = tab_menu(&s.browser, tab);
                        let blocking = s.browser.tab(tab).and_then(|t| s.content.site_blocking(t));
                        add_site_blocking(&mut entries, blocking);
                        if !s.has_panels() {
                            entries.retain(|e| {
                                !matches!(
                                    e,
                                    MenuEntry::Item {
                                        action: TabAction::AddPanel,
                                        ..
                                    }
                                )
                            });
                        }
                        entries
                    }
                    MenuTarget::Folder(folder) => folder_menu(&s.browser, folder),
                    MenuTarget::Space(space) => space_menu(&s.browser, space),
                    MenuTarget::Spaces => switcher_menu(&s.browser),
                    MenuTarget::Strip => strip_menu(&s.browser),
                    MenuTarget::Panel(id) => s.panel_menu(id),
                };
                if entries.is_empty() {
                    return None;
                }
                s.menu.target = Some(request.target);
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
        // Dismissed without a pick: forget the target.
        self.with_state(|s| s.menu.target = None);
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
