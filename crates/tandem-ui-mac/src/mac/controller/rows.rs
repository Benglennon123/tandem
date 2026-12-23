//! One sidebar row or tile: its views and how to build them.

use super::*;

/// Size of the favicon, or its stand-in, in a tab row.
pub(super) const ROW_BADGE: f64 = 18.0;
/// Corner radius of the stand-in favicon. Smaller than any token, to suit its size.
pub(super) const BADGE_RADIUS: f64 = 5.0;
/// Point size of the smallest glyphs: fold chevrons and close crosses.
pub(super) const ICON_TINY: f64 = 9.0;
/// Size of a status dot: the working dot and the needs-you dot.
pub(super) const STATUS_DOT: f64 = 6.0;
/// Size of a kept tab's lock, where the dot sits.
pub(super) const STATUS_LOCK: f64 = 10.0;
/// Size of a tab row's close button.
pub(super) const CLOSE_BUTTON: f64 = 20.0;

/// Views for one row or tile in the sidebar.
pub(super) struct RowViews {
    pub(super) root: Retained<Surface>,
    pub(super) badge: Option<Retained<Surface>>,
    pub(super) letter: Option<Retained<NSTextField>>,
    /// Tab rows only: the site's favicon, and the bytes it shows now.
    pub(super) favicon: Option<(Retained<NSImageView>, ShownFavicon)>,
    pub(super) title: Option<Retained<NSTextField>>,
    pub(super) close: Option<Retained<Surface>>,
    pub(super) spinner: Option<Retained<NSProgressIndicator>>,
    pub(super) emphasis: std::cell::Cell<bool>,
    /// The row shows its icon alone, as a pinned tab in the strip does. What
    /// sits at a wider row's right end goes to the icon's corner.
    pub(super) icon_only: std::cell::Cell<bool>,
    /// Tab rows only: room kept at the right of the title, for what shows there.
    pub(super) title_end: std::cell::Cell<f64>,
    /// The ink the row wears for the page color it shows: dark, light, or the window's.
    pub(super) dressed: std::cell::Cell<Option<bool>>,
    /// Tab rows only: an agent tab's status line, and a dot that breathes while it works.
    pub(super) status: Option<Retained<NSTextField>>,
    pub(super) pulse: Option<Retained<Surface>>,
    /// Tab rows only: a lock where the dot sits, while the human keeps the tab.
    pub(super) lock: Option<Retained<NSImageView>>,
    /// Tab rows only: the speaker that shows sound and mutes on click.
    pub(super) speaker: Option<super::audio::Speaker>,
    /// Tab rows only: the way back on a pinned tab that left its pinned page.
    pub(super) marker: Option<super::pinned_marker::Marker>,
    /// Group headers only: the fold chevron and the tab count.
    pub(super) chevron: Option<(Retained<NSImageView>, std::cell::Cell<&'static str>)>,
    pub(super) count: Option<Retained<NSTextField>>,
    /// The tabs hairline only: "Clear", shown on hover at the line's end.
    pub(super) clear: Option<Retained<NSTextField>>,
    /// The tabs hairline only: the line itself.
    pub(super) rule: Option<Retained<Surface>>,
}

/// The PNG bytes a favicon view shows now, so it is only decoded again on change.
pub(super) type ShownFavicon = RefCell<Option<Arc<[u8]>>>;

/// Shows `png` in a tab row's favicon view, decoding it only when it changes.
/// Returns true when the view shows an image.
pub(super) fn show_favicon(
    view: &NSImageView,
    shown: &ShownFavicon,
    png: Option<&Arc<[u8]>>,
) -> bool {
    let same = match (shown.borrow().as_ref(), png) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if !same {
        let image = png.and_then(|bytes| {
            let data = NSData::with_bytes(bytes);
            NSImage::initWithData(NSImage::alloc(), &data)
        });
        view.setImage(image.as_deref());
        view.setHidden(image.is_none());
        shown.replace(png.cloned());
    }
    !view.isHidden()
}

/// Builds `item`'s row at `rect`. `across` is true in the tab strip, where a
/// folder header hugs its name.
pub(super) fn build_row(
    mtm: MainThreadMarker,
    item: SidebarItem,
    rect: Rect,
    across: bool,
) -> RowViews {
    let (w, h) = (rect.width, rect.height);
    let unselected = Fill::Row {
        selected: false,
        hovered: false,
    };
    match item {
        SidebarItem::Header(section) => {
            // The hairline between pinned tabs and yours. "Clear" shows at its
            // right end on hover, and the line gives way to it.
            let root = Surface::new(mtm, Fill::Clear, radius::ROW);
            root.setFrame(ns_rect(rect));
            let line = Surface::new(mtm, Fill::Separator, 0.0);
            line.setFrame(ns_rect(Rect::new(
                space::S8,
                (h / 2.0).round(),
                w - 2.0 * space::S8,
                HAIRLINE,
            )));
            line.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&line);
            let clear = section.clearable().then(|| {
                let clear = label(mtm, "Clear", text::CAPTION, Face::Ui, Color::Ink2);
                clear.setAlignment(objc2_app_kit::NSTextAlignment::Right);
                let width = layout::CLEAR_WIDTH - space::S8;
                place_label(&clear, w - space::S8 - width, width, h);
                clear.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                clear.setToolTip(Some(&NSString::from_str(
                    "Close these tabs. Reopen closed tab brings them back.",
                )));
                clear.setHidden(true);
                root.addSubview(&clear);
                clear
            });
            RowViews {
                root,
                badge: None,
                letter: None,
                favicon: None,
                title: None,
                close: None,
                spinner: None,
                emphasis: std::cell::Cell::new(false),
                icon_only: std::cell::Cell::new(false),
                title_end: std::cell::Cell::new(CLOSE_BUTTON + space::S8),
                dressed: std::cell::Cell::new(None),
                chevron: None,
                count: None,
                clear,
                status: None,
                pulse: None,
                lock: None,
                speaker: None,
                marker: None,
                rule: Some(line),
            }
        }
        SidebarItem::Folder(_) => build_folder_row(mtm, rect, across),
        // Tiles are built by `essentials`; a tile asked for here gets a row.
        SidebarItem::Tab(_) | SidebarItem::Essential(_) => {
            let root = Surface::new(mtm, unselected, radius::ROW);
            root.setFrame(ns_rect(rect));
            let size = ROW_BADGE;
            let badge_frame = Rect::new(space::S8, (h - size) / 2.0, size, size);
            let badge = Surface::new(mtm, Fill::Badge, BADGE_RADIUS);
            badge.setFrame(ns_rect(badge_frame));
            let letter = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink);
            center_text(&letter);
            place_label(&letter, 0.0, size, size);
            badge.addSubview(&letter);
            let favicon = NSImageView::initWithFrame(
                NSImageView::alloc(mtm),
                ns_rect(Rect::new(0.0, 0.0, size, size)),
            );
            favicon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            favicon.setHidden(true);
            badge.addSubview(&favicon);
            root.addSubview(&badge);

            let spinner =
                NSProgressIndicator::initWithFrame(NSProgressIndicator::alloc(mtm), NSRect::ZERO);
            spinner.setStyle(NSProgressIndicatorStyle::Spinning);
            spinner.setControlSize(NSControlSize::Small);
            spinner.setIndeterminate(true);
            spinner.setDisplayedWhenStopped(false);
            spinner.setFrame(ns_rect(badge_frame));
            spinner.setHidden(true);
            root.addSubview(&spinner);

            let title_x = super::agent_rows::TITLE_X;
            let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
            place_label(&title, title_x, w - title_x - CLOSE_BUTTON - space::S8, h);
            title.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&title);

            let close = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
            close.setFrame(ns_rect(Rect::new(
                w - CLOSE_BUTTON - space::S8,
                (h - CLOSE_BUTTON) / 2.0,
                CLOSE_BUTTON,
                CLOSE_BUTTON,
            )));
            close.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            let icon = symbol_view(mtm, "xmark", ICON_TINY, Weight::Medium, Color::Ink2);
            icon.setFrame(ns_rect(Rect::new(0.0, 0.0, CLOSE_BUTTON, CLOSE_BUTTON)));
            close.addSubview(&icon);
            close.setHidden(true);
            root.addSubview(&close);

            // Agent tabs: the agent's status line under the title, in mono, the
            // agent's voice. `update_agent_line` places it.
            let status = label(mtm, "", text::CAPTION, Face::Mono, Color::Ink3);
            status.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            status.setHidden(true);
            root.addSubview(&status);
            let pulse_dot = Surface::new(mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
            pulse_dot.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            pulse_dot.setHidden(true);
            root.addSubview(&pulse_dot);
            let lock = symbol_view(mtm, "lock.fill", STATUS_LOCK, Weight::Medium, Color::Ink3);
            lock.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            lock.setHidden(true);
            root.addSubview(&lock);
            let speaker = super::audio::Speaker::new(mtm, &root);
            let marker = super::pinned_marker::Marker::new(mtm, &root);
            RowViews {
                root,
                badge: Some(badge),
                letter: Some(letter),
                favicon: Some((favicon, RefCell::new(None))),
                title: Some(title),
                close: Some(close),
                spinner: Some(spinner),
                emphasis: std::cell::Cell::new(false),
                icon_only: std::cell::Cell::new(false),
                title_end: std::cell::Cell::new(CLOSE_BUTTON + space::S8),
                dressed: std::cell::Cell::new(None),
                chevron: None,
                count: None,
                clear: None,
                status: Some(status),
                pulse: Some(pulse_dot),
                lock: Some(lock),
                speaker: Some(speaker),
                marker: Some(marker),
                rule: None,
            }
        }
        SidebarItem::NewTab => {
            let root = Surface::new(mtm, unselected, radius::ROW);
            root.setFrame(ns_rect(rect));
            let icon = symbol_view(mtm, "plus", text::SMALL.size, Weight::Medium, Color::Ink2);
            icon.setFrame(ns_rect(Rect::new(
                space::S8,
                (h - ROW_BADGE) / 2.0,
                ROW_BADGE,
                ROW_BADGE,
            )));
            root.addSubview(&icon);
            let title_x = space::S8 + ROW_BADGE + space::S8;
            let title = label(mtm, "New tab", text::BODY, Face::Ui, Color::Ink2);
            place_label(&title, title_x, w - title_x, h);
            title.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            root.addSubview(&title);
            RowViews {
                root,
                badge: None,
                letter: None,
                favicon: None,
                title: None,
                close: None,
                spinner: None,
                emphasis: std::cell::Cell::new(false),
                icon_only: std::cell::Cell::new(false),
                title_end: std::cell::Cell::new(CLOSE_BUTTON + space::S8),
                dressed: std::cell::Cell::new(None),
                chevron: None,
                count: None,
                clear: None,
                status: None,
                pulse: None,
                lock: None,
                speaker: None,
                marker: None,
                rule: None,
            }
        }
    }
}

/// A folder header: the group header's chevron and count, with the folder's
/// name in ink, since the folder is yours.
fn build_folder_row(mtm: MainThreadMarker, rect: Rect, across: bool) -> RowViews {
    let (w, h) = (rect.width, rect.height);
    let root = Surface::new(
        mtm,
        Fill::Row {
            selected: false,
            hovered: false,
        },
        radius::ROW,
    );
    root.setFrame(ns_rect(rect));
    let box_ = space::S16;
    let chevron = symbol_view(mtm, "chevron.down", ICON_TINY, Weight::Medium, Color::Ink3);
    chevron.setFrame(ns_rect(Rect::new(space::S8, (h - box_) / 2.0, box_, box_)));
    root.addSubview(&chevron);
    let (name_x, end) = if across {
        (layout::STRIP_FOLDER_NAME, layout::STRIP_FOLDER_COUNT)
    } else {
        (space::S8 + ROW_BADGE + space::S8, space::S48)
    };
    let name = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
    place_label(&name, name_x, w - name_x - end, h);
    name.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    root.addSubview(&name);
    let count = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
    count.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    place_label(&count, w - space::S8 - space::S32, space::S32, h);
    count.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
    root.addSubview(&count);
    RowViews {
        root,
        badge: None,
        letter: None,
        favicon: None,
        title: Some(name),
        close: None,
        spinner: None,
        emphasis: std::cell::Cell::new(false),
        icon_only: std::cell::Cell::new(false),
        title_end: std::cell::Cell::new(CLOSE_BUTTON + space::S8),
        dressed: std::cell::Cell::new(None),
        chevron: Some((chevron, std::cell::Cell::new("chevron.down"))),
        count: Some(count),
        clear: None,
        status: None,
        pulse: None,
        lock: None,
        speaker: None,
        marker: None,
        rule: None,
    }
}
