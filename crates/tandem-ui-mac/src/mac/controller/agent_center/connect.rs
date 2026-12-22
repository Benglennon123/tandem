//! Connect an agent on the agents page: a heading over the [`ConnectPanel`] the welcome
//! shows too, in a column that scrolls. It is what the page opens on before any agent
//! has worked here.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_connect::Setup;

use super::body::rect;
use crate::mac::connect::ConnectPanel;
use crate::mac::settings::{Flipped, paragraph, place_text};
use crate::mac::style::label;
use crate::model::connect::{ABOUT, TITLE};
use crate::tokens::{Color, Face, space, text};

/// The pane, in a column that scrolls.
pub(super) struct Connect {
    scroll: Retained<NSScrollView>,
    view: Retained<Flipped>,
    title: Retained<NSTextField>,
    about: Retained<NSTextField>,
    panel: Rc<ConnectPanel>,
    /// The column's width, set by the page.
    width: Cell<f64>,
}

impl Connect {
    /// Builds the column, hidden, on `parent`.
    pub(super) fn new(mtm: MainThreadMarker, setup: Setup, parent: &NSView) -> Rc<Self> {
        Rc::new_cyclic(|me: &Weak<Self>| {
            let me = me.clone();
            let panel = ConnectPanel::new(mtm, setup, "agents_page", move || {
                if let Some(this) = me.upgrade() {
                    this.layout();
                }
            });
            let view = Flipped::new(mtm);
            let title = label(mtm, TITLE, text::NAME, Face::Display, Color::Ink);
            let about = paragraph(mtm, ABOUT, text::BODY, Color::Ink2);
            for v in [&*title as &NSView, &*about, panel.view()] {
                view.addSubview(v);
            }
            let scroll = super::page::scroll_view(mtm);
            scroll.setDocumentView(Some(&view));
            scroll.setHidden(true);
            parent.addSubview(&scroll);
            Self {
                scroll,
                view,
                title,
                about,
                panel,
                width: Cell::new(0.0),
            }
        })
    }

    /// The scroll view, so the page can pass it wheel scrolls.
    pub(super) fn scroll(&self) -> &NSScrollView {
        &self.scroll
    }

    /// Looks for the apps again and lays the column out.
    pub(super) fn refresh(&self) {
        self.panel.refresh(self.width.get());
        self.layout();
    }

    /// Shows the column at `frame`, `width` wide inside it, or hides it.
    pub(super) fn place(&self, frame: Option<NSRect>, width: f64) {
        self.scroll.setHidden(frame.is_none());
        let Some(frame) = frame else { return };
        self.scroll.setFrame(frame);
        if (self.width.replace(width) - width).abs() > f64::EPSILON {
            self.refresh();
        }
    }

    fn layout(&self) {
        let width = self.width.get();
        self.title.setFrame(rect(0.0, 0.0, width, text::NAME.line));
        let mut y = text::NAME.line + space::S8;
        y += place_text(&self.about, 0.0, y, width) + space::S24;
        let panel = self.panel.view();
        panel.setFrameOrigin(NSPoint::new(0.0, y));
        y += panel.frame().size.height + space::S48;
        self.view.setFrameSize(NSSize::new(width, y));
    }
}
