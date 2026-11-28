//! The menu bar, rendered from the model's layout. AppKit routes key
//! equivalents for us and the human can find every shortcut in a menu.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

use crate::model::keys::{
    BarEntry, BarItem, BarMenu, MenuAction, Modifiers, SystemAction, menu_bar,
};

fn item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<Sel>,
    key: &str,
    modifiers: NSEventModifierFlags,
) -> Retained<NSMenuItem> {
    // SAFETY: the action is either a standard responder selector or our
    // controller's `performChromeCommand:`, both taking one object argument.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    };
    item.setKeyEquivalentModifierMask(modifiers);
    item
}

fn flags(m: Modifiers) -> NSEventModifierFlags {
    let mut f = NSEventModifierFlags::empty();
    if m.command {
        f |= NSEventModifierFlags::Command;
    }
    if m.shift {
        f |= NSEventModifierFlags::Shift;
    }
    if m.control {
        f |= NSEventModifierFlags::Control;
    }
    if m.option {
        f |= NSEventModifierFlags::Option;
    }
    f
}

/// Builds the app's main menu from the model's [`menu_bar`], with chrome
/// commands targeting `target`: one window's controller, or the multi-window
/// coordinator. Both answer `performChromeCommand:`.
pub(crate) fn main_menu(mtm: MainThreadMarker, target: &AnyObject) -> Retained<NSMenu> {
    let bar = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(""));
    for menu in menu_bar() {
        add_submenu(mtm, &bar, &menu, target);
    }
    bar
}

fn add_submenu(mtm: MainThreadMarker, parent: &NSMenu, model: &BarMenu, target: &AnyObject) {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(&model.title));
    for entry in &model.entries {
        match entry {
            BarEntry::Item(entry) => menu.addItem(&bar_item(mtm, entry, target)),
            BarEntry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            BarEntry::Submenu(sub) => add_submenu(mtm, &menu, sub, target),
        }
    }
    let holder = item(mtm, &model.title, None, "", NSEventModifierFlags::empty());
    holder.setSubmenu(Some(&menu));
    parent.addItem(&holder);
}

/// The standard responder selector for a system item.
fn selector(action: SystemAction) -> Sel {
    match action {
        // `showSettings:` travels the responder chain to the app delegate.
        SystemAction::Settings => sel!(showSettings:),
        SystemAction::CheckForUpdates => sel!(checkForUpdates:),
        SystemAction::Welcome => sel!(showWelcome:),
        SystemAction::Hide => sel!(hide:),
        SystemAction::Quit => sel!(terminate:),
        SystemAction::Undo => sel!(undo:),
        SystemAction::Redo => sel!(redo:),
        SystemAction::Cut => sel!(cut:),
        SystemAction::Copy => sel!(copy:),
        SystemAction::Paste => sel!(paste:),
        SystemAction::SelectAll => sel!(selectAll:),
        SystemAction::Minimize => sel!(performMiniaturize:),
        SystemAction::FullScreen => sel!(toggleFullScreen:),
        SystemAction::CloseWindow => sel!(performClose:),
    }
}

/// A menu item for one model entry. Chrome commands run on `target`; system
/// items have no target and travel the responder chain.
fn bar_item(mtm: MainThreadMarker, model: &BarItem, target: &AnyObject) -> Retained<NSMenuItem> {
    let mods = flags(model.modifiers);
    let entry = match model.action {
        MenuAction::Chrome(command) => {
            let entry = item(
                mtm,
                &model.title,
                Some(sel!(performChromeCommand:)),
                &model.key,
                mods,
            );
            entry.setTag(command.tag());
            // SAFETY: the target implements performChromeCommand: and lives as long as
            // the chrome or the coordinator, which own the menu's lifetime in practice.
            unsafe { entry.setTarget(Some(target)) };
            entry
        }
        MenuAction::System(action) => {
            item(mtm, &model.title, Some(selector(action)), &model.key, mods)
        }
    };
    // Alternate keys, such as ⌘+ for zoom in, work while their item stays hidden.
    if model.hidden {
        entry.setHidden(true);
        entry.setAllowsKeyEquivalentWhenHidden(true);
    }
    entry
}
