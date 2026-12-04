//! The views of one download's row: the file's icon, its name, the quiet line,
//! and the slot at its right that holds the ring while it runs, the age once it
//! finished, and the row's button on hover.

use std::cell::Cell;
use std::time::SystemTime;

use objc2::MainThreadOnly as _;
use objc2_app_kit::NSTextAlignment;

use super::super::*;
use super::files::file_icon;
use super::ring::ProgressRing;
use crate::model::closed_panel::ago;
use crate::model::downloads::list::{DOWNLOADS_ACTION, DownloadRow};
use crate::model::downloads::{Download, DownloadStatus, Ring};

/// Side of the file icon at a row's left.
const ICON: f64 = space::S16;
/// Where text starts in a row.
const TEXT_X: f64 = space::S8 + ICON + space::S8;
/// Top of a row's name.
const TITLE_Y: f64 = 3.0;
/// Top of a row's second line.
const LINE_Y: f64 = 19.0;

/// Views for one download's row.
pub(super) struct RowViews {
    pub(super) root: Retained<Surface>,
    icon: Retained<NSImageView>,
    /// The icon was made from the finished file.
    icon_final: Cell<bool>,
    pub(super) name: Retained<NSTextField>,
    line: Retained<NSTextField>,
    /// The line is in the agent's voice now.
    agent: Cell<bool>,
    age: Retained<NSTextField>,
    ring_host: Retained<Surface>,
    ring: ProgressRing,
    pub(super) button: Retained<Surface>,
    button_icon: Retained<NSImageView>,
    button_symbol: Cell<&'static str>,
    /// Still running, so the slot holds the ring rather than the age.
    running: Cell<bool>,
}

impl RowViews {
    /// Builds an empty row in `parent`.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView) -> Self {
        let root = Surface::new(
            mtm,
            Fill::Row {
                selected: false,
                hovered: false,
            },
            radius::ROW,
        );
        let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        root.addSubview(&icon);
        // Settled: the name a step quieter than an open tab's, until hovered.
        let name = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
        root.addSubview(&name);
        let line = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
        root.addSubview(&line);
        let age = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
        age.setAlignment(NSTextAlignment::Right);
        root.addSubview(&age);
        let ring_host = Surface::new(mtm, Fill::Clear, 0.0);
        root.addSubview(&ring_host);
        let ring = ProgressRing::new(mtm, &ring_host);
        ring.place(DOWNLOADS_ACTION);
        let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
        button.setHidden(true);
        let button_icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
        button_icon.setContentTintColor(Some(&color(Color::Ink2)));
        button.addSubview(&button_icon);
        root.addSubview(&button);
        parent.addSubview(&root);
        Self {
            root,
            icon,
            icon_final: Cell::new(false),
            name,
            line,
            agent: Cell::new(false),
            age,
            ring_host,
            ring,
            button,
            button_icon,
            button_symbol: Cell::new(""),
            running: Cell::new(false),
        }
    }

    /// Sets the row's texts, icon, ring and button from `download`, at `now`.
    pub(super) fn update(&self, mtm: MainThreadMarker, download: &Download, now: SystemTime) {
        set_text(&self.name, &download.name());
        set_text(&self.line, &download.status_line());
        // Mono and the accent only for what an agent did. Yours stays in ink.
        let agent = download.agent.is_some();
        if self.agent.replace(agent) != agent {
            let face = if agent { Face::Mono } else { Face::Ui };
            self.line.setFont(Some(&font(mtm, text::SMALL, face)));
        }
        let tint = if agent { Color::Accent } else { Color::Ink3 };
        self.line.setTextColor(Some(&color(tint)));
        let done = download.status == DownloadStatus::Done;
        if self.icon.image().is_none() || (done && !self.icon_final.replace(true)) {
            self.icon.setImage(Some(&file_icon(&download.path)));
        }
        let running = !download.status.is_finished();
        self.running.set(running);
        self.ring.show(running.then(|| Ring {
            fraction: download.fraction(),
            agent,
        }));
        let age = download
            .finished
            .map(|at| ago(now.duration_since(at).unwrap_or_default()))
            .unwrap_or_default();
        set_text(&self.age, &age);
        let action = download.action();
        if self.button_symbol.replace(action.symbol()) != action.symbol() {
            self.button_icon
                .setImage(symbol(action.symbol(), ICON_TINY, Weight::Medium).as_deref());
        }
        self.button
            .setToolTip(Some(&NSString::from_str(action.label())));
    }

    /// Lights the row under the pointer: its name turns ink and its button
    /// takes the slot. `on_button` fills the button too.
    pub(super) fn light(&self, over: bool, on_button: bool) {
        self.root.set_fill(Fill::Row {
            selected: false,
            hovered: over,
        });
        let tint = if over { Color::Ink } else { Color::Ink2 };
        self.name.setTextColor(Some(&color(tint)));
        self.button.setHidden(!over);
        self.button.set_fill(Fill::Tool { hovered: on_button });
        let running = self.running.get();
        self.ring_host.setHidden(over || !running);
        self.age.setHidden(over || running);
    }

    /// Frames the row at its place in the list.
    pub(super) fn place(&self, row: &DownloadRow) {
        if self.root.frame().size.width <= 0.0 {
            // A new row appears in place, never grows out of a corner.
            animate(0.0, || self.frame(row));
        } else {
            self.frame(row);
        }
    }

    fn frame(&self, row: &DownloadRow) {
        let rect = row.rect;
        let local = |r: Rect| Rect::new(r.x - rect.x, r.y - rect.y, r.width, r.height);
        self.root.setFrame(ns_rect(rect));
        self.icon.setFrame(ns_rect(Rect::new(
            space::S8,
            (rect.height - ICON) / 2.0,
            ICON,
            ICON,
        )));
        let slot = local(row.slot);
        let text_w = (slot.x - space::S4 - TEXT_X).max(0.0);
        self.name
            .setFrame(ns_rect(Rect::new(TEXT_X, TITLE_Y, text_w, text::BODY.line)));
        self.line
            .setFrame(ns_rect(Rect::new(TEXT_X, LINE_Y, text_w, text::SMALL.line)));
        place_label(&self.age, slot.x, slot.width, rect.height);
        let button = local(row.button);
        self.ring_host.setFrame(ns_rect(button));
        self.button.setFrame(ns_rect(button));
        self.button_icon
            .setFrame(ns_rect(Rect::new(0.0, 0.0, button.width, button.height)));
    }

    /// Takes the row out of the list.
    pub(super) fn remove(&self) {
        self.root.removeFromSuperview();
    }
}
