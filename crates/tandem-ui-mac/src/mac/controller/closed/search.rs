//! The search field at the Closed list's top. Typing narrows the list as you
//! type. Up and Down move the highlight through the matches, and Return reopens
//! the highlighted tab, or the first one found. ⌘⌫ removes the highlighted tab
//! from the list. Escape clears the search, or closes the panel when it is
//! already empty.
//!
//! The field sits beside the panel, not inside it, because the panel takes
//! every click on itself.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
};
use objc2_foundation::{NSNotification, NSObject, NSString};

use super::super::ROWS_DURATION;
use super::super::{ChromeController, State};
use crate::mac::input_field::{input_field, keep_one_line};
use crate::mac::style::{color, font, ns_rect};
use crate::mac::views::{Fill, Surface};
use crate::model::closed_panel::SEARCH_PLACEHOLDER;
use crate::model::layout::Rect;
use crate::tokens::{Color, Face, radius, space, text};

/// What a key in the field asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SearchKey {
    /// Return: reopen the highlighted tab, or the first one found.
    Open,
    /// Up arrow: highlight the row above.
    Up,
    /// Down arrow: highlight the row below.
    Down,
    /// Escape: clear the search, or close the panel.
    Escape,
}

/// Instance variables of [`SearchDelegate`].
pub(crate) struct SearchDelegateIvars {
    controller: Weak<ChromeController>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The methods match the AppKit delegate
    // signatures, and the weak ivar is only read on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemClosedSearchDelegate"]
    #[ivars = SearchDelegateIvars]
    pub(crate) struct SearchDelegate;

    unsafe impl NSObjectProtocol for SearchDelegate {}

    unsafe impl NSControlTextEditingDelegate for SearchDelegate {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            if let Some(controller) = self.ivars().controller.load() {
                controller.with_state(State::closed_search_typed);
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, selector: Sel) -> bool {
            if selector == sel!(deleteToBeginningOfLine:) {
                // ⌘⌫ removes the highlighted row. With none, the field deletes.
                return self
                    .ivars()
                    .controller
                    .load()
                    .and_then(|c| c.with_state(State::forget_highlighted_closed))
                    .unwrap_or(false)
                    .into();
            }
            let key = if selector == sel!(insertNewline:) {
                Some(SearchKey::Open)
            } else if selector == sel!(moveUp:) {
                Some(SearchKey::Up)
            } else if selector == sel!(moveDown:) {
                Some(SearchKey::Down)
            } else if selector == sel!(cancelOperation:) {
                Some(SearchKey::Escape)
            } else {
                None
            };
            if let (Some(key), Some(controller)) = (key, self.ivars().controller.load()) {
                controller.with_state(|s| s.closed_search_key(key));
            }
            key.is_some()
        }
    }

    unsafe impl NSTextFieldDelegate for SearchDelegate {}
);

impl SearchDelegate {
    fn new(mtm: MainThreadMarker, controller: &ChromeController) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SearchDelegateIvars {
            controller: Weak::from(controller),
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// The field on its quiet well, at the top of the panel.
pub(super) struct Search {
    well: Retained<Surface>,
    pub(super) field: Retained<NSTextField>,
    /// Keeps the field's delegate alive.
    _delegate: Retained<SearchDelegate>,
}

impl Search {
    /// Builds the field in `parent`, the panel.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        parent: &NSView,
    ) -> Self {
        let delegate = SearchDelegate::new(mtm, controller);
        // Your own search, on the address bar's well. Ink, never the accent.
        let well = Surface::new(mtm, Fill::Address { hovered: false }, radius::CONTROL);
        parent.addSubview(&well);
        let field = input_field(mtm, &font(mtm, text::BODY, Face::Ui), SEARCH_PLACEHOLDER);
        field.setTextColor(Some(&color(Color::Ink)));
        // SAFETY: the delegate lives as long as the field, in this struct.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        well.addSubview(&field);
        Self {
            well,
            field,
            _delegate: delegate,
        }
    }

    /// Lets go of the keys and drops what the field held, as the panel folds.
    pub(super) fn reset(&self) {
        self.field.abortEditing();
        self.clear();
    }

    /// Frames the well at `rect`, in its parent's coordinates.
    pub(super) fn place(&self, rect: Rect) {
        self.well.setFrame(ns_rect(rect));
        let pad = space::S8;
        let h = text::BODY.line + 2.0;
        self.field.setFrame(ns_rect(Rect::new(
            pad,
            ((rect.height - h) / 2.0).round(),
            (rect.width - 2.0 * pad).max(0.0),
            h,
        )));
    }

    /// Puts the keys in the field.
    pub(super) fn focus(&self) {
        if let Some(window) = self.field.window() {
            window.makeFirstResponder(Some(&self.field));
        }
    }

    /// What the field holds.
    pub(super) fn text(&self) -> String {
        self.field.stringValue().to_string()
    }

    /// Empties the field.
    pub(super) fn clear(&self) {
        self.field.setStringValue(&NSString::from_str(""));
    }
}

impl State {
    /// The search changed: narrow the list.
    fn closed_search_typed(&mut self) {
        keep_one_line(&self.closed.search.field);
        let query = self.closed.search.text();
        if self.closed.model.set_query(&query) {
            self.render(0.0);
        }
    }

    /// Return or Escape in the search.
    fn closed_search_key(&mut self, key: SearchKey) {
        match key {
            SearchKey::Up | SearchKey::Down => self.closed.step(key == SearchKey::Down),
            SearchKey::Open => {
                let lit = self.closed.highlighted();
                let first = lit.or_else(|| self.closed.entries.first().map(|e| e.tab));
                if let Some(tab) = first {
                    self.reopen_picked(tab);
                    self.render(ROWS_DURATION);
                }
            }
            SearchKey::Escape if !self.closed.model.query().is_empty() => {
                self.closed.search.clear();
                self.closed_search_typed();
            }
            SearchKey::Escape => self.toggle_closed_panel(),
        }
    }
}
