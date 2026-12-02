//! A menu of choices the app builds, popped up at the pointer, such as the tailors on
//! a page. It runs its own event loop and returns what was picked.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSString};

/// One line of a pop-up menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuLine {
    /// A row to pick.
    Choice {
        /// Its words, in sentence case.
        title: String,
        /// Whether it shows a check.
        checked: bool,
        /// False to show it greyed out.
        enabled: bool,
    },
    /// A line between groups.
    Separator,
}

struct PickerIvars {
    picked: Cell<Option<isize>>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. `pick:` takes one object argument, as menu
    // actions do, and the ivar is a plain Cell used on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemChoicePicker"]
    #[ivars = PickerIvars]
    struct Picker;

    impl Picker {
        #[unsafe(method(pick:))]
        fn pick(&self, sender: Option<&NSMenuItem>) {
            self.ivars().picked.set(sender.map(NSMenuItem::tag));
        }
    }

    unsafe impl NSObjectProtocol for Picker {}
);

impl Picker {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PickerIvars {
            picked: Cell::new(None),
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// Shows `lines` at the pointer and waits. Returns the index in `lines` of the row
/// picked, or `None` when the menu closed without one.
#[must_use]
pub fn pop_up_at_pointer(lines: &[MenuLine]) -> Option<usize> {
    let mtm = MainThreadMarker::new()?;
    let picker = Picker::new(mtm);
    let target: &AnyObject = &picker;
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(""));
    menu.setAutoenablesItems(false);
    for (index, line) in lines.iter().enumerate() {
        match line {
            MenuLine::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            MenuLine::Choice {
                title,
                checked,
                enabled,
            } => {
                // SAFETY: `pick:` is the picker's own one-argument action.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(title),
                        Some(sel!(pick:)),
                        &NSString::from_str(""),
                    )
                };
                item.setTag(isize::try_from(index).ok()?);
                item.setEnabled(*enabled);
                item.setState(if *checked {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
                // SAFETY: the picker outlives the menu, which only runs below.
                unsafe { item.setTarget(Some(target)) };
                menu.addItem(&item);
            }
        }
    }
    // Screen coordinates, so no view is needed. Blocks until the menu closes.
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
    let picked = picker.ivars().picked.get()?;
    usize::try_from(picked).ok()
}
