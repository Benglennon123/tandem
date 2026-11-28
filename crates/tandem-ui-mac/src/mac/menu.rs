//! The menu bar. Every chrome shortcut lives here, so AppKit routes key
//! equivalents for us and the human can find them in a menu.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

use crate::model::keys::{MenuGroup, Modifiers, Shortcut, alternate_shortcuts, shortcuts};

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

fn submenu(mtm: MainThreadMarker, bar: &NSMenu, title: &str) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
    let holder = item(mtm, title, None, "", NSEventModifierFlags::empty());
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
    menu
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

/// Builds the app's main menu, with chrome commands targeting `target`: one window's
/// controller, or the multi-window coordinator. Both answer `performChromeCommand:`.
pub(crate) fn main_menu(mtm: MainThreadMarker, target: &AnyObject) -> Retained<NSMenu> {
    let cmd = NSEventModifierFlags::Command;
    let bar = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(""));

    let app = submenu(mtm, &bar, "tandem");
    // No target: `showSettings:` travels the responder chain to the app delegate.
    app.addItem(&item(mtm, "Settings…", Some(sel!(showSettings:)), ",", cmd));
    let none = NSEventModifierFlags::empty();
    // Also handled by the app delegate, which hides it in builds that cannot update.
    app.addItem(&item(
        mtm,
        "Check for updates…",
        Some(sel!(checkForUpdates:)),
        "",
        none,
    ));
    app.addItem(&item(
        mtm,
        "Welcome to tandem",
        Some(sel!(showWelcome:)),
        "",
        none,
    ));
    app.addItem(&NSMenuItem::separatorItem(mtm));
    app.addItem(&item(mtm, "Hide tandem", Some(sel!(hide:)), "h", cmd));
    app.addItem(&NSMenuItem::separatorItem(mtm));
    app.addItem(&item(mtm, "Quit tandem", Some(sel!(terminate:)), "q", cmd));

    let file = submenu(mtm, &bar, "File");
    // The command bar's text field needs these to cut, copy and paste.
    let edit = submenu(mtm, &bar, "Edit");
    for (title, action, key, mods) in [
        ("Undo", sel!(undo:), "z", cmd),
        ("Redo", sel!(redo:), "z", cmd | NSEventModifierFlags::Shift),
        ("Cut", sel!(cut:), "x", cmd),
        ("Copy", sel!(copy:), "c", cmd),
        ("Paste", sel!(paste:), "v", cmd),
        ("Select All", sel!(selectAll:), "a", cmd),
    ] {
        edit.addItem(&item(mtm, title, Some(action), key, mods));
    }
    // Find in page follows, from the shortcut list.
    edit.addItem(&NSMenuItem::separatorItem(mtm));
    let view = submenu(mtm, &bar, "View");
    // Filled below, then hung at the bottom of View.
    let developer = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Developer"));
    let tab = submenu(mtm, &bar, "Tab");
    let spaces = submenu(mtm, &bar, "Spaces");
    let history = submenu(mtm, &bar, "History");
    let window = submenu(mtm, &bar, "Window");
    window.addItem(&item(
        mtm,
        "Minimize",
        Some(sel!(performMiniaturize:)),
        "m",
        cmd,
    ));
    window.addItem(&item(
        mtm,
        "Enter Full Screen",
        Some(sel!(toggleFullScreen:)),
        "f",
        cmd | NSEventModifierFlags::Control,
    ));
    window.addItem(&item(
        mtm,
        "Close Window",
        Some(sel!(performClose:)),
        "w",
        cmd | NSEventModifierFlags::Shift,
    ));

    let menu_for = |s: &Shortcut| match s.group {
        MenuGroup::File => &file,
        MenuGroup::Edit => &edit,
        MenuGroup::View => &view,
        MenuGroup::Tab => &tab,
        MenuGroup::Spaces => &spaces,
        MenuGroup::Developer => &developer,
        MenuGroup::History => &history,
    };
    for s in shortcuts() {
        menu_for(&s).addItem(&command_item(mtm, &s, target));
    }
    // Alternate keys, such as ⌘+ for zoom in, work while their item stays hidden.
    for s in alternate_shortcuts() {
        let entry = command_item(mtm, &s, target);
        entry.setHidden(true);
        entry.setAllowsKeyEquivalentWhenHidden(true);
        menu_for(&s).addItem(&entry);
    }
    view.addItem(&NSMenuItem::separatorItem(mtm));
    let holder = item(mtm, "Developer", None, "", NSEventModifierFlags::empty());
    holder.setSubmenu(Some(&developer));
    view.addItem(&holder);
    bar
}

/// A menu item that runs a chrome command on `target`.
fn command_item(mtm: MainThreadMarker, s: &Shortcut, target: &AnyObject) -> Retained<NSMenuItem> {
    let entry = item(
        mtm,
        &s.title,
        Some(sel!(performChromeCommand:)),
        &s.key,
        flags(s.modifiers),
    );
    entry.setTag(s.command.tag());
    // SAFETY: the target implements performChromeCommand: and lives as long as
    // the chrome or the coordinator, which own the menu's lifetime in practice.
    unsafe { entry.setTarget(Some(target)) };
    entry
}
