//! The tailors section: every tailor with a button to turn it on or off and one to
//! delete it, then the sites tailors are off for. A tailor that waits for review says
//! so. It is reviewed on its site, where the human sees what it does. See ADR 0046.
//!
//! The store is the app's, handed over with [`set_tailor_store`]. The rows and their
//! words are `model::tailors`. Rows are built again on each refresh and after each
//! press, since tailors come and go.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_tailors::{SitePattern, TailorStore};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_text};
use crate::model::tailors::{EMPTY, SettingsRow, settings_rows};
use crate::tokens::{Color, space, text};

thread_local! {
    /// The app's tailor store, once tailors are on.
    static STORE: RefCell<Option<Arc<TailorStore>>> = const { RefCell::new(None) };
}

/// Gives Settings the app's tailor store. Call on the main thread.
pub fn set_tailor_store(store: Arc<TailorStore>) {
    STORE.with(|s| *s.borrow_mut() = Some(store));
}

fn store() -> Option<Arc<TailorStore>> {
    STORE.with(|s| s.borrow().clone())
}

/// What a press does.
#[derive(Clone)]
enum Press {
    SetOn(String, bool),
    Discard(String),
    Delete(String),
    SiteOn(SitePattern),
}

pub(super) struct TailorsSection {
    cx: Weak<Cx>,
    view: Retained<Flipped>,
    /// The views of the rows shown now, taken down on the next build.
    shown: RefCell<Vec<Retained<NSView>>>,
    weak: RefCell<Weak<Self>>,
}

impl TailorsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let this = Rc::new(Self {
            cx: Rc::downgrade(cx),
            view: Flipped::new(cx.mtm),
            shown: RefCell::new(Vec::new()),
            weak: RefCell::new(Weak::new()),
        });
        *this.weak.borrow_mut() = Rc::downgrade(&this);
        this.build();
        this
    }

    fn press(&self, press: &Press) {
        let Some(store) = store() else { return };
        let done = match press {
            Press::SetOn(id, on) => store.set_on(id, *on).map(|_| ()),
            Press::Discard(id) => store.discard(id).map(|_| ()),
            Press::Delete(id) => store.delete(id),
            Press::SiteOn(site) => store.set_site_off(site, false),
        };
        if let Err(error) = done {
            tracing::warn!(%error, "could not change a tailor");
        }
        self.build();
    }

    fn button(&self, cx: &Cx, title: &str, press: Press) -> Retained<NSView> {
        let weak = self.weak.borrow().clone();
        let button = cx.button(title, move || {
            if let Some(this) = weak.upgrade() {
                this.press(&press);
            }
        });
        Retained::into_super(Retained::into_super(button))
    }

    fn add(&self, view: Retained<NSView>) -> Retained<NSView> {
        self.view.addSubview(&view);
        self.shown.borrow_mut().push(view.clone());
        view
    }

    fn text(&self, cx: &Cx, s: &str, small: bool) -> Retained<NSTextField> {
        let field = if small {
            cx.paragraph(s, text::SMALL, Color::Ink2)
        } else {
            cx.label(s, text::BODY, Color::Ink)
        };
        self.add(Retained::into_super(Retained::into_super(field.clone())));
        field
    }

    /// Places buttons right to left from the body's edge. Returns the width used.
    fn buttons(&self, buttons: Vec<Retained<NSView>>, y: f64) -> f64 {
        let mut right = BODY_WIDTH;
        for button in buttons.into_iter().rev() {
            let width = button.fittingSize().width.ceil().max(space::S48 * 2.0);
            right -= width;
            button.setFrame(NSRect::new(
                NSPoint::new(right, y),
                NSSize::new(width, CONTROL_HEIGHT),
            ));
            self.add(button);
            right -= space::S8;
        }
        BODY_WIDTH - right
    }

    fn row(&self, cx: &Cx, row: &SettingsRow, y: f64) -> f64 {
        let block = text::BODY.line + text::SMALL.line;
        let mid = y + ((block - CONTROL_HEIGHT) / 2.0).round();
        let mut buttons = Vec::new();
        match row.on {
            Some(on) => {
                let title = if on { "Turn off" } else { "Turn on" };
                buttons.push(self.button(cx, title, Press::SetOn(row.id.clone(), !on)));
                buttons.push(self.button(cx, "Delete", Press::Delete(row.id.clone())));
            }
            None => buttons.push(self.button(cx, "Discard", Press::Discard(row.id.clone()))),
        }
        let used = self.buttons(buttons, mid);
        let width = BODY_WIDTH - used - space::S16;
        let name = self.text(cx, &row.name, false);
        name.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(width, text::BODY.line),
        ));
        let detail = self.text(cx, &row.detail, true);
        let height = place_text(&detail, 0.0, y + text::BODY.line, width);
        (text::BODY.line + height).max(block)
    }

    /// Builds every row from the store as it is now.
    fn build(&self) {
        for view in self.shown.borrow_mut().drain(..) {
            view.removeFromSuperview();
        }
        let Some(cx) = self.cx.upgrade() else { return };
        let store = store();
        let tailors = store
            .as_ref()
            .and_then(|s| s.list().ok())
            .unwrap_or_default();
        let off = store
            .as_ref()
            .and_then(|s| s.sites_off().ok())
            .unwrap_or_default();
        let mut y = 0.0;
        if tailors.is_empty() {
            let empty = self.text(&cx, EMPTY, true);
            y += place_text(&empty, 0.0, y, BODY_WIDTH) + space::S12;
        }
        for row in settings_rows(&tailors) {
            y += self.row(&cx, &row, y) + space::S12;
        }
        if !off.is_empty() {
            y += space::S12;
            let heading = self.text(&cx, "Off for these sites", false);
            heading.setFrame(NSRect::new(
                NSPoint::new(0.0, y),
                NSSize::new(BODY_WIDTH, text::BODY.line),
            ));
            y += text::BODY.line + space::S8;
            for site in off {
                let mid = y;
                let used = self.buttons(
                    vec![self.button(&cx, "Turn on", Press::SiteOn(site.clone()))],
                    mid,
                );
                let name = self.text(&cx, &site.to_string(), true);
                let line = ((CONTROL_HEIGHT - text::SMALL.line) / 2.0).round();
                place_text(&name, 0.0, y + line, BODY_WIDTH - used - space::S16);
                y += CONTROL_HEIGHT + space::S8;
            }
        }
        self.view.set_height((y - space::S8).max(0.0));
        cx.relayout();
    }
}

impl Section for TailorsSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        self.build();
    }
}
