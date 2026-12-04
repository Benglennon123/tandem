//! The downloads shelf: a short list at the bottom of the sidebar, and the
//! ring that fills on the downloads button while files arrive.
//!
//! Each row shows the file name, a status line and, while bytes arrive, a thin
//! progress bar. Your downloads stay in ink. An agent's download gets the 1 pt
//! accent outline and its status line in mono, the agent's voice, so you can see
//! who brought the file in. The row's button cancels, shows the file in Finder or
//! removes the row. A click on a finished row opens the file.
//!
//! The model and geometry live in [`crate::model::downloads`]. This module draws
//! them, and its `impl State` block applies engine reports and pointer presses.

pub(super) mod ring;

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSImageView, NSTextAlignment, NSTextField, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSString, NSURL};

use tandem_core::TabId;

use super::{ChromeController, ROWS_DURATION, State, handler};
use crate::mac::style::{color, font, label, ns_rect, place_label, set_text, symbol};
use crate::mac::views::{EventView, Fill, Handler, Outline, Pointer, Source, Surface};
use crate::model::downloads::{
    Change, Download, DownloadId, DownloadStatus, DownloadUpdate, Downloads, RowAction,
    SHELF_ACTION, SHELF_ROW, ShelfHit, ShelfLayout, agent_for, notice, shelf_layout,
};
use crate::model::layout::Rect;
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, space, text};

/// Size of the file glyph at the left of a row.
const ICON: f64 = space::S16;
/// Height of the progress bar under the status line.
const BAR: f64 = 2.0;
/// Point size of the button glyphs, to match the tab close cross.
const ICON_TINY: f64 = 9.0;
/// Where text starts in a row.
const TEXT_X: f64 = space::S8 + ICON + space::S8;
/// Top of the file name in a row.
const NAME_Y: f64 = 3.0;
/// Top of the status line in a row.
const STATUS_Y: f64 = 19.0;

/// Views for one download row.
struct RowViews {
    root: Retained<Surface>,
    icon: Retained<NSImageView>,
    icon_symbol: Cell<&'static str>,
    name: Retained<NSTextField>,
    status: Retained<NSTextField>,
    /// The face the status line uses now: mono for an agent, the UI face for you.
    status_face: Cell<Face>,
    track: Retained<Surface>,
    bar: Retained<Surface>,
    button: Retained<Surface>,
    button_icon: Retained<NSImageView>,
    button_symbol: Cell<&'static str>,
}

/// The downloads this session and the shelf that lists them.
pub(super) struct DownloadShelf {
    model: Downloads,
    views: ShelfViews,
}

impl DownloadShelf {
    /// The shelf's view, for working out what a click lands on.
    pub(super) fn host(&self) -> &NSView {
        &self.views.root
    }

    /// The downloads the shelf lists.
    pub(super) fn model(&self) -> &Downloads {
        &self.model
    }

    /// Builds the shelf on top of the sidebar background, above the tab list.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        parent: &NSView,
    ) -> Self {
        Self {
            model: Downloads::default(),
            views: ShelfViews::new(mtm, parent, handler(controller)),
        }
    }
}

impl State {
    /// A download moved on. Credits a new one to the agent driving `tab`, if any.
    pub(crate) fn download_changed(&mut self, tab: Option<TabId>, update: DownloadUpdate) {
        if let Some(tab) = tab {
            // A tab stays loaded while its download runs. See `model::unload`.
            let running = update.status == DownloadStatus::InProgress;
            self.idle.download(tab, update.id, running);
        }
        let tab = tab.and_then(|t| self.browser.tab(t));
        let agent = agent_for(tab).map(str::to_owned);
        let before = self.downloads.model.shown().len();
        let id = update.id;
        let was = self.downloads.model.get(id).map(|d| d.status);
        let change = self.downloads.model.apply(update, agent.as_deref());
        // The shelf may be out of sight, so say when one of yours starts or ends.
        if let Some(message) = self.downloads.model.get(id).and_then(|d| notice(was, d)) {
            self.show_notice(&message);
        }
        // In the strip the shelf hides behind its button. A new download opens it.
        let after = self.downloads.model.shown().len();
        if after > before {
            self.ui.strip.shelf_open.set(true);
        } else if after == 0 {
            self.ui.strip.shelf_open.set(false);
        }
        match change {
            Change::None => {}
            Change::Progress => {
                self.sync_shelf();
                if self.on_top() {
                    self.update_download_ring();
                    self.apply_strip_shelf(&self.chrome_now());
                } else {
                    let (w, h) = self.sidebar_size();
                    self.apply_shelf_frames(w, h);
                }
            }
            Change::List => self.render(ROWS_DURATION),
        }
    }

    /// Creates and removes shelf rows and sets their text. Part of the render pass.
    pub(super) fn sync_shelf(&mut self) {
        let shelf = &mut self.downloads;
        shelf.views.sync(self.mtm, &shelf.model);
    }

    /// Frames the shelf at the bottom of a sidebar `width` by `height`. Returns the
    /// height it takes from the tab list.
    pub(super) fn apply_shelf_frames(&self, width: f64, height: f64) -> f64 {
        let layout = shelf_layout(&self.downloads.model, width, height);
        self.apply_shelf_layout(&layout);
        layout.height()
    }

    /// Frames the shelf's views to match `layout`.
    pub(super) fn apply_shelf_layout(&self, layout: &ShelfLayout) {
        let shelf = &self.downloads;
        shelf.views.apply_frames(layout, &shelf.model);
    }

    /// A pointer event on the downloads shelf.
    pub(super) fn shelf_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let (w, h) = self.shelf_size();
        let layout = shelf_layout(&self.downloads.model, w, h);
        let Some(hit) = self.downloads.views.pointer(kind, x, y, &layout) else {
            return true;
        };
        let model = &mut self.downloads.model;
        match hit {
            ShelfHit::Clear => {
                if model.clear_finished() {
                    self.render(ROWS_DURATION);
                }
            }
            ShelfHit::Row(id) => {
                if let Some(path) = model.done_path(id) {
                    open_file(path);
                }
            }
            ShelfHit::Action(id, RowAction::Cancel) => self.content.cancel_download(id),
            ShelfHit::Action(id, RowAction::ShowInFinder) => {
                if let Some(path) = model.done_path(id) {
                    show_in_finder(path);
                }
            }
            ShelfHit::Action(id, RowAction::Remove) => {
                if model.remove(id) {
                    self.render(ROWS_DURATION);
                }
            }
        }
        true
    }
}

/// The shelf's views. Hidden while there are no downloads.
struct ShelfViews {
    root: Retained<EventView>,
    header: Retained<NSTextField>,
    clear: Retained<NSTextField>,
    rows: HashMap<DownloadId, RowViews>,
    hover: Cell<Option<ShelfHit>>,
}

impl ShelfViews {
    /// Builds the shelf on top of the sidebar. `handler` gets its pointer events
    /// with [`Source::Downloads`].
    fn new(mtm: MainThreadMarker, parent: &NSView, handler: Handler) -> Self {
        let root = EventView::new(mtm, Source::Downloads, true, false);
        root.set_handler(handler);
        root.track_pointer();
        root.setHidden(true);
        parent.addSubview(&root);
        // Group header: caption, sentence case, ink-3.
        let header = label(mtm, "Downloads", text::CAPTION, Face::Ui, Color::Ink3);
        root.addSubview(&header);
        let clear = label(mtm, "Clear", text::CAPTION, Face::Ui, Color::Ink2);
        clear.setAlignment(NSTextAlignment::Right);
        clear.setToolTip(Some(&NSString::from_str("Clear finished downloads")));
        root.addSubview(&clear);
        Self {
            root,
            header,
            clear,
            rows: HashMap::new(),
            hover: Cell::new(None),
        }
    }

    /// Creates and removes rows, and sets every text, color and fill. No frames.
    fn sync(&mut self, mtm: MainThreadMarker, downloads: &Downloads) {
        let shown = downloads.shown();
        self.rows.retain(|id, row| {
            let keep = shown.iter().any(|d| d.id == *id);
            if !keep {
                row.root.removeFromSuperview();
            }
            keep
        });
        for download in shown {
            let row = self
                .rows
                .entry(download.id)
                .or_insert_with(|| build_row(mtm, &self.root));
            update_row(mtm, row, download);
        }
        self.clear.setHidden(!downloads.has_finished());
        self.root.setHidden(shown.is_empty());
        self.update_hover();
    }

    /// Sets the frames from `layout`, and each bar's length from `downloads`.
    /// Animates inside an animation group.
    fn apply_frames(&self, layout: &ShelfLayout, downloads: &Downloads) {
        self.root.setFrame(ns_rect(layout.frame));
        let h = layout.header;
        place_label(&self.header, h.x, h.width, h.height);
        if let Some(c) = layout.clear {
            place_label(&self.clear, c.x, c.width, c.height);
        }
        for (id, rect, button, _) in &layout.rows {
            let (Some(row), Some(download)) = (self.rows.get(id), downloads.get(*id)) else {
                continue;
            };
            row.root.setFrame(ns_rect(*rect));
            let w = rect.width;
            row.icon.setFrame(ns_rect(Rect::new(
                space::S8,
                (SHELF_ROW - ICON) / 2.0,
                ICON,
                ICON,
            )));
            let text_w = (w - TEXT_X - SHELF_ACTION - space::S12).max(0.0);
            set_line(&row.name, TEXT_X, NAME_Y, text_w, text::BODY);
            set_line(&row.status, TEXT_X, STATUS_Y, text_w, text::SMALL);
            let track = Rect::new(TEXT_X, SHELF_ROW - BAR - 2.0, text_w, BAR);
            row.track.setFrame(ns_rect(track));
            let fraction = download.fraction().unwrap_or(0.0);
            row.bar
                .setFrame(ns_rect(Rect::new(0.0, 0.0, track.width * fraction, BAR)));
            row.button.setFrame(ns_rect(Rect::new(
                button.x - rect.x,
                button.y - rect.y,
                button.width,
                button.height,
            )));
            row.button_icon
                .setFrame(ns_rect(Rect::new(0.0, 0.0, button.width, button.height)));
        }
    }

    /// Tracks the pointer over the shelf. Returns what a press landed on.
    fn pointer(&self, kind: Pointer, x: f64, y: f64, layout: &ShelfLayout) -> Option<ShelfHit> {
        let hit = match kind {
            Pointer::Exited => None,
            _ => layout.hit(x, y),
        };
        if self.hover.replace(hit) != hit {
            self.update_hover();
        }
        (kind == Pointer::Down).then_some(hit).flatten()
    }

    /// Hover fills, button visibility and the "Clear" emphasis.
    fn update_hover(&self) {
        let hover = self.hover.get();
        for (id, row) in &self.rows {
            let over_row =
                matches!(hover, Some(ShelfHit::Row(h) | ShelfHit::Action(h, _)) if h == *id);
            let over_button = matches!(hover, Some(ShelfHit::Action(h, _)) if h == *id);
            row.root.set_fill(Fill::Row {
                selected: false,
                hovered: over_row,
            });
            row.button.setHidden(!over_row);
            row.button.set_fill(Fill::Tool {
                hovered: over_button,
            });
        }
        let tint = if hover == Some(ShelfHit::Clear) {
            Color::Ink
        } else {
            Color::Ink2
        };
        self.clear.setTextColor(Some(&color(tint)));
    }
}

fn set_line(label: &NSTextField, x: f64, y: f64, width: f64, style: TypeStyle) {
    label.setFrame(ns_rect(Rect::new(x, y, width, style.line)));
}

fn build_row(mtm: MainThreadMarker, parent: &NSView) -> RowViews {
    let root = Surface::new(
        mtm,
        Fill::Row {
            selected: false,
            hovered: false,
        },
        radius::ROW,
    );
    let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), objc2_foundation::NSRect::ZERO);
    icon.setContentTintColor(Some(&color(Color::Ink2)));
    root.addSubview(&icon);
    let name = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
    root.addSubview(&name);
    let status = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
    root.addSubview(&status);
    let track = Surface::new(mtm, Fill::Separator, BAR / 2.0);
    track.set_clips(true);
    root.addSubview(&track);
    let bar = Surface::new(mtm, Fill::Status(Color::Ink2), BAR / 2.0);
    track.addSubview(&bar);
    let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    button.setHidden(true);
    let button_icon =
        NSImageView::initWithFrame(NSImageView::alloc(mtm), objc2_foundation::NSRect::ZERO);
    button_icon.setContentTintColor(Some(&color(Color::Ink2)));
    button.addSubview(&button_icon);
    root.addSubview(&button);
    parent.addSubview(&root);
    RowViews {
        root,
        icon,
        icon_symbol: Cell::new(""),
        name,
        status,
        status_face: Cell::new(Face::Ui),
        track,
        bar,
        button,
        button_icon,
        button_symbol: Cell::new(""),
    }
}

fn update_row(mtm: MainThreadMarker, row: &RowViews, download: &Download) {
    let agent = download.agent.is_some();
    set_text(&row.name, &download.name());
    set_text(&row.status, &download.status_line());
    // Mono and the accent only for what an agent did. Yours stays in ink.
    let face = if agent { Face::Mono } else { Face::Ui };
    if row.status_face.replace(face) != face {
        row.status.setFont(Some(&font(mtm, text::SMALL, face)));
    }
    let status_tint = if agent { Color::Accent } else { Color::Ink2 };
    row.status.setTextColor(Some(&color(status_tint)));
    row.root.set_outline(agent.then_some(Outline {
        color: Color::Accent,
        width: HAIRLINE,
    }));
    row.bar.set_fill(Fill::Status(if agent {
        Color::Accent
    } else {
        Color::Ink2
    }));
    let running = download.status == DownloadStatus::InProgress;
    row.track.setHidden(!running);

    let glyph = match download.status {
        DownloadStatus::InProgress => "arrow.down.circle",
        DownloadStatus::Done => "doc",
        DownloadStatus::Cancelled | DownloadStatus::Failed => "exclamationmark.circle",
    };
    set_symbol(&row.icon, &row.icon_symbol, glyph, text::BODY.size);
    let action = download.action();
    set_symbol(
        &row.button_icon,
        &row.button_symbol,
        action.symbol(),
        ICON_TINY,
    );
    row.button
        .setToolTip(Some(&NSString::from_str(action.label())));
}

fn set_symbol(view: &NSImageView, shown: &Cell<&'static str>, name: &'static str, size: f64) {
    if shown.replace(name) != name {
        view.setImage(symbol(name, size, Weight::Medium).as_deref());
    }
}

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// Opens a downloaded file with its default app. Gatekeeper checks quarantined
/// files first.
fn open_file(path: &Path) {
    if !NSWorkspace::sharedWorkspace().openURL(&file_url(path)) {
        tracing::warn!(path = %path.display(), "could not open the download");
    }
}

/// Shows a downloaded file selected in a Finder window.
fn show_in_finder(path: &Path) {
    let urls = NSArray::from_retained_slice(&[file_url(path)]);
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&urls);
}
