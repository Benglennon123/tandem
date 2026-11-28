//! The find bar: a small sheet at the top right of the page.
//!
//! It shows the active tab's [`Finds`] entry: the query field, the match count
//! ("3 of 12") and buttons for the previous match, the next match and closing.
//! Finding is the human's own action, so the bar is paper and ink with no accent.
//!
//! Return goes to the next match, Shift-Return to the previous one, and Escape
//! closes the bar. ⌘F, ⌘G and ⇧⌘G arrive as [`Command`]s through the menu.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSButton, NSControl, NSControlTextEditingDelegate, NSEventModifierFlags,
    NSFocusRingType, NSTextAlignment, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
    NSWindowOrderingMode,
};
use objc2_foundation::{NSNotification, NSObject, NSRect, NSString};
use tandem_core::TabId;

use super::{ChromeController, PILL_HEIGHT, State};
use crate::mac::style::{
    FADE_DURATION, animate, color, font, label, ns_rect, place_label, set_text, symbol,
};
use crate::mac::views::{Fill, Surface};
use crate::model::layout::{ChromeLayout, Rect};
use crate::model::{Command, FindCount, FindRequest, Finds};
use crate::tokens::{Color, Face, Weight, radius, space, text};

/// Width of the find bar.
const BAR_WIDTH: f64 = 360.0;
/// Height of the find bar. Matches the control pill.
const BAR_HEIGHT: f64 = PILL_HEIGHT;
/// Width kept for the match count, enough for "999 of 999".
const COUNT_WIDTH: f64 = 72.0;
/// Size of each icon button.
const BUTTON: f64 = 20.0;

/// Instance variables of [`FindDelegate`].
pub(crate) struct FindDelegateIvars {
    controller: Weak<ChromeController>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The methods match the AppKit delegate
    // and action signatures, and the weak ivar is only read on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemFindDelegate"]
    #[ivars = FindDelegateIvars]
    pub(crate) struct FindDelegate;

    impl FindDelegate {
        #[unsafe(method(findPrevious:))]
        fn find_previous(&self, _sender: Option<&AnyObject>) {
            self.perform(Command::FindPrevious);
        }

        #[unsafe(method(findNext:))]
        fn find_next(&self, _sender: Option<&AnyObject>) {
            self.perform(Command::FindNext);
        }

        #[unsafe(method(closeFind:))]
        fn close_find(&self, _sender: Option<&AnyObject>) {
            self.perform(Command::CloseFind);
        }
    }

    unsafe impl NSObjectProtocol for FindDelegate {}

    unsafe impl NSControlTextEditingDelegate for FindDelegate {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            if let Some(controller) = self.ivars().controller.load() {
                controller.with_state(State::find_typed);
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, selector: Sel) -> bool {
            let command = if selector == sel!(insertNewline:) {
                Some(if shift_held(self.mtm()) {
                    Command::FindPrevious
                } else {
                    Command::FindNext
                })
            } else if selector == sel!(cancelOperation:) {
                Some(Command::CloseFind)
            } else {
                None
            };
            if let Some(command) = command {
                self.perform(command);
            }
            command.is_some()
        }
    }

    unsafe impl NSTextFieldDelegate for FindDelegate {}
);

impl FindDelegate {
    fn new(mtm: MainThreadMarker, controller: &ChromeController) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(FindDelegateIvars {
            controller: Weak::from(controller),
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn perform(&self, command: Command) {
        if let Some(controller) = self.ivars().controller.load() {
            controller.perform(command);
        }
    }
}

/// True when Shift is held for the key event being handled now.
fn shift_held(mtm: MainThreadMarker) -> bool {
    NSApplication::sharedApplication(mtm)
        .currentEvent()
        .is_some_and(|e| e.modifierFlags().contains(NSEventModifierFlags::Shift))
}

/// The find bar's views, plus every tab's find state.
pub(super) struct FindBar {
    finds: Finds,
    host: Retained<Surface>,
    field: Retained<NSTextField>,
    count: Retained<NSTextField>,
    buttons: Vec<Retained<NSButton>>,
    /// Keeps the field's delegate and the buttons' target alive.
    _delegate: Retained<FindDelegate>,
    /// The tab whose state the bar shows now.
    shown: Option<TabId>,
    /// Give the field focus and select its text on the next sync.
    focus: bool,
}

impl FindBar {
    /// The bar's view, for working out what a click lands on.
    pub(super) fn host(&self) -> &NSView {
        &self.host
    }

    /// Builds the hidden find bar inside `root`, below `above` so the command bar covers it.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        let delegate = FindDelegate::new(mtm, controller);

        // A floating sheet, like the control pill, but all ink: this is the human's search.
        let host = Surface::new(mtm, Fill::Sheet, radius::CONTROL);
        host.set_shadow(true);
        host.setHidden(true);
        root.addSubview_positioned_relativeTo(&host, NSWindowOrderingMode::Below, Some(above));

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&font(mtm, text::BODY, Face::Ui)));
        field.setTextColor(Some(&color(Color::Ink)));
        field.setPlaceholderString(Some(&NSString::from_str("Find in page")));
        field.setUsesSingleLineMode(true);
        if let Some(cell) = field.cell() {
            cell.setScrollable(true);
            cell.setWraps(false);
        }
        // SAFETY: the delegate lives as long as the bar, which lives as long as the window.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        host.addSubview(&field);

        let count = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
        count.setAlignment(NSTextAlignment::Right);
        host.addSubview(&count);

        let target: &AnyObject = &delegate;
        let buttons = [
            ("chevron.up", sel!(findPrevious:), "Previous match"),
            ("chevron.down", sel!(findNext:), "Next match"),
            ("xmark", sel!(closeFind:), "Close"),
        ]
        .into_iter()
        .map(|(name, action, tip)| {
            // SAFETY: the target implements the action, taking one object argument,
            // and is kept alive by the bar for as long as the button exists.
            let button = unsafe {
                match symbol(name, text::SMALL.size, Weight::Medium) {
                    Some(image) => NSButton::buttonWithImage_target_action(
                        &image,
                        Some(target),
                        Some(action),
                        mtm,
                    ),
                    None => NSButton::buttonWithTitle_target_action(
                        &NSString::from_str(tip),
                        Some(target),
                        Some(action),
                        mtm,
                    ),
                }
            };
            button.setBordered(false);
            button.setContentTintColor(Some(&color(Color::Ink2)));
            button.setToolTip(Some(&NSString::from_str(tip)));
            host.addSubview(&button);
            button
        })
        .collect();

        Self {
            finds: Finds::default(),
            host,
            field,
            count,
            buttons,
            _delegate: delegate,
            shown: None,
            focus: false,
        }
    }

    /// Lays out the bar's contents for its fixed size.
    fn layout(&self) {
        let pad = space::S12;
        let gap = space::S4;
        let buttons_w = BUTTON * 3.0 + gap * 2.0;
        let buttons_x = BAR_WIDTH - space::S8 - buttons_w;
        let count_x = buttons_x - space::S8 - COUNT_WIDTH;
        place_label(&self.field, pad, count_x - space::S8 - pad, BAR_HEIGHT);
        place_label(&self.count, count_x, COUNT_WIDTH, BAR_HEIGHT);
        for (i, button) in self.buttons.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let x = buttons_x + i as f64 * (BUTTON + gap);
            button.setFrame(ns_rect(Rect::new(
                x,
                (BAR_HEIGHT - BUTTON) / 2.0,
                BUTTON,
                BUTTON,
            )));
        }
    }
}

impl State {
    /// Runs a find command on the active tab.
    pub(super) fn find_command(&mut self, command: Command) {
        let Some(tab) = self.browser.active_tab().map(|t| t.id) else {
            return;
        };
        let bar = &mut self.find;
        let request = match command {
            Command::Find => {
                bar.focus = true;
                bar.finds.open(tab)
            }
            Command::FindNext | Command::FindPrevious => {
                let was_open = bar.finds.is_open(tab);
                let request = bar.finds.step(tab, command == Command::FindNext);
                bar.focus = !was_open && request.is_none();
                request
            }
            Command::CloseFind => {
                if bar.finds.close(tab) {
                    if bar.field.currentEditor().is_some() {
                        self.ui.window.makeFirstResponder(None);
                    }
                    self.content.stop_finding(tab);
                    self.content.focus_page(tab);
                }
                None
            }
            _ => None,
        };
        if let Some(request) = request {
            self.run_find(tab, &request);
        }
        self.render(0.0);
    }

    /// True when a find command can run now. Escape only closes an open bar, so
    /// it still reaches the page and the command bar otherwise.
    pub(super) fn find_enabled(&self, command: Command) -> bool {
        let Some(tab) = self.browser.active_tab().map(|t| t.id) else {
            return false;
        };
        if self.command.is_open() {
            return false;
        }
        command != Command::CloseFind || self.find.finds.is_open(tab)
    }

    /// The page reported a match count for its search.
    pub(crate) fn set_find_count(&mut self, tab: TabId, count: FindCount) {
        if self.find.finds.set_count(tab, count)
            && self.find.shown == Some(tab)
            && let Some(find) = self.find.finds.get(tab)
        {
            set_text(&self.find.count, &find.label());
        }
    }

    /// The human typed in the find field.
    fn find_typed(&mut self) {
        let Some(tab) = self.find.shown else { return };
        let query = self.find.field.stringValue().to_string();
        if let Some(request) = self.find.finds.set_query(tab, &query) {
            self.run_find(tab, &request);
        }
        if let Some(find) = self.find.finds.get(tab) {
            set_text(&self.find.count, &find.label());
        }
    }

    fn run_find(&mut self, tab: TabId, request: &FindRequest) {
        tracing::debug!(%tab, forward = request.forward, next = request.find_next, "find in page");
        if request.query.is_empty() {
            self.content.stop_finding(tab);
        } else {
            self.content.find(tab, request);
        }
    }

    /// Shows the bar over the active tab if its find is open, and hides it otherwise.
    pub(super) fn sync_find(&mut self, chrome: &ChromeLayout) {
        let browser = &self.browser;
        self.find.finds.retain(|t| browser.tab(t).is_some());
        let active = self.browser.active_tab();
        let below_pill = active.is_some_and(|t| t.agent.is_some());
        let open = active.map(|t| t.id).and_then(|t| {
            self.find
                .finds
                .get(t)
                .filter(|f| f.open)
                .map(|f| (t, f.clone()))
        });
        let bar = &mut self.find;
        let Some((tab, find)) = open else {
            bar.focus = false;
            if bar.shown.take().is_some() {
                bar.host.setHidden(true);
            }
            return;
        };

        if bar.shown != Some(tab) {
            bar.field.setStringValue(&NSString::from_str(&find.query));
            if bar.shown.is_none() {
                bar.host.setHidden(false);
                bar.host.setAlphaValue(0.0);
                let host = bar.host.clone();
                animate(FADE_DURATION, || host.setAlphaValue(1.0));
            }
            bar.shown = Some(tab);
        }
        set_text(&bar.count, &find.label());

        let c = chrome.content;
        // Clear of the control pill on an agent's tab.
        let top = if below_pill {
            space::S12 + PILL_HEIGHT + space::S8
        } else {
            space::S12
        };
        let frame = Rect::new(
            (c.x + c.width - BAR_WIDTH - space::S12).max(c.x),
            c.y + top,
            BAR_WIDTH.min(c.width),
            BAR_HEIGHT,
        );
        bar.host.setFrame(ns_rect(frame));
        bar.layout();

        if std::mem::take(&mut bar.focus) {
            self.ui.window.makeFirstResponder(Some(&bar.field));
            // SAFETY: selectText: accepts a nil sender.
            unsafe { bar.field.selectText(None) };
        }
    }
}
