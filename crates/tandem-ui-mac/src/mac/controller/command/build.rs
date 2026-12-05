//! The command bar's views and how to build them.

use super::super::glance::keys::KeyMonitor;
use super::super::rows::{BADGE_RADIUS, ROW_BADGE, ShownFavicon};
use super::super::*;
use crate::model::command::{ListLayout, MAX_ITEMS};

/// Corner radius of the command bar: a floating panel.
pub(in crate::mac::controller) const COMMAND_RADIUS: f64 = radius::SHEET;

/// Most key hints along the foot.
const MAX_KEY_HINTS: usize = 3;

/// Views for one command bar result: an icon, the title, quiet detail after
/// it, and a note at the right.
pub(in crate::mac::controller) struct ResultViews {
    pub(super) root: Retained<Surface>,
    /// The square behind a stand-in favicon, holding the letter and the favicon.
    pub(super) badge: Retained<Surface>,
    pub(super) letter: Retained<NSTextField>,
    pub(super) favicon: Retained<NSImageView>,
    pub(super) shown: ShownFavicon,
    /// A symbol in place of a site: a search, an action or an address.
    pub(super) glyph: Retained<NSImageView>,
    pub(super) glyph_name: std::cell::Cell<&'static str>,
    /// The size the glyph was drawn at: "lead" for the top hit's.
    pub(super) glyph_key: std::cell::Cell<&'static str>,
    /// The row is the top hit now: taller, with a larger icon and title.
    pub(super) lead: bool,
    pub(super) title: Retained<NSTextField>,
    /// The title, the characters it marks as matched, and whether it was drawn
    /// as the top hit, as shown now.
    pub(super) marked: std::cell::RefCell<(String, Vec<usize>, bool)>,
    pub(super) detail: Retained<NSTextField>,
    pub(super) note: Retained<NSTextField>,
    /// The detail is in the agent's voice now: mono, in the accent.
    pub(super) agent: bool,
    /// The note is in the agent's voice now: mono, in a tone's color.
    pub(super) note_agent: bool,
}

/// One key hint along the foot: the key, then what it does.
pub(in crate::mac::controller) struct KeyHintViews {
    pub(super) key: Retained<NSTextField>,
    pub(super) words: Retained<NSTextField>,
}

/// The command bar's views.
pub(in crate::mac::controller) struct CommandViews {
    /// The flat paper that dims the page while the bar is open.
    pub(super) dim: Retained<Surface>,
    pub(in crate::mac::controller) scrim: Retained<EventView>,
    pub(in crate::mac::controller) host: Retained<Surface>,
    pub(super) panel: Retained<Surface>,
    pub(super) body: Retained<Surface>,
    /// The magnifier, or the highlighted row's symbol.
    pub(super) icon: Retained<NSImageView>,
    pub(super) icon_name: std::cell::Cell<&'static str>,
    /// The highlighted row's site icon, in place of the magnifier.
    pub(super) site: Retained<NSImageView>,
    pub(super) site_shown: ShownFavicon,
    /// What Return does with the inline completion, after it in the input.
    pub(super) suffix: Retained<NSTextField>,
    pub(in crate::mac::controller) field: Retained<NSTextField>,
    pub(super) separator: Retained<Surface>,
    pub(super) results: Retained<EventView>,
    pub(super) rows: Vec<ResultViews>,
    pub(super) headers: Vec<Retained<NSTextField>>,
    pub(super) foot_rule: Retained<Surface>,
    pub(super) keys: Vec<KeyHintViews>,
    /// Command is held: the highlighted row offers its second action.
    pub(super) alt: bool,
    /// The key hints show along the foot this time the bar is open.
    pub(super) hints: bool,
    /// What VoiceOver was last told about the highlighted row.
    pub(super) announced: String,
    /// Watches Command and Command Return while the bar is open.
    pub(super) watch: Option<KeyMonitor>,
    pub(super) controller: Weak<ChromeController>,
    /// Where the shown rows sit, for the pointer.
    pub(in crate::mac::controller) layout: ListLayout,
    pub(super) shown: bool,
    /// The inline completion the field shows after the typed text, selected.
    pub(in crate::mac::controller) completion: String,
}

pub(in crate::mac::controller) fn build_command(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> CommandViews {
    // Paper, not glass: a flat dim over the page, no blur. Below the click
    // catcher, so a click anywhere still closes the bar.
    let dim = Surface::new(mtm, Fill::Scrim, radius::SHEET);
    dim.set_clips(true);
    dim.setHidden(true);
    root.addSubview(&dim);

    let scrim = EventView::new(mtm, Source::Scrim, true, false);
    scrim.set_handler(handler(controller));
    scrim.setHidden(true);
    root.addSubview(&scrim);

    let host = Surface::new(mtm, Fill::Clear, COMMAND_RADIUS);
    host.set_shadow(true);
    host.setHidden(true);
    root.addSubview(&host);

    // Paper, not glass: a flat sheet, no blur.
    let panel = Surface::new(mtm, Fill::Sheet, COMMAND_RADIUS);
    panel.set_clips(true);
    host.addSubview(&panel);
    let body = Surface::new(mtm, Fill::Clear, 0.0);
    body.setAutoresizingMask(fill_mask());
    panel.addSubview(&body);

    let icon = symbol_view(
        mtm,
        "magnifyingglass",
        text::HEADING.size,
        Weight::Regular,
        Color::Ink3,
    );
    body.addSubview(&icon);
    let site = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
    site.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    site.setHidden(true);
    body.addSubview(&site);

    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setFont(Some(&font(
        mtm,
        TypeStyle {
            weight: Weight::Regular,
            ..text::HEADING
        },
        Face::Ui,
    )));
    field.setTextColor(Some(&color(Color::Ink)));
    field.setPlaceholderString(Some(&NSString::from_str("Search or enter address")));
    field.setUsesSingleLineMode(true);
    if let Some(cell) = field.cell() {
        cell.setScrollable(true);
        cell.setWraps(false);
    }
    // SAFETY: the controller outlives the field; both live as long as the window.
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(controller))) };
    body.addSubview(&field);
    let suffix = label(
        mtm,
        "",
        TypeStyle {
            weight: Weight::Regular,
            ..text::HEADING
        },
        Face::Ui,
        Color::Ink3,
    );
    suffix.setHidden(true);
    body.addSubview(&suffix);

    let separator = Surface::new(mtm, Fill::Separator, 0.0);
    body.addSubview(&separator);

    let results = EventView::new(mtm, Source::Results, true, false);
    results.set_handler(handler(controller));
    results.track_pointer();
    body.addSubview(&results);

    let headers = (0..MAX_ITEMS)
        .map(|_| {
            let header = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
            header.setHidden(true);
            results.addSubview(&header);
            header
        })
        .collect();
    let rows = (0..MAX_ITEMS).map(|_| build_row(mtm, &results)).collect();

    let foot_rule = Surface::new(mtm, Fill::Separator, 0.0);
    body.addSubview(&foot_rule);
    let keys = (0..MAX_KEY_HINTS)
        .map(|_| {
            let key = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink2);
            let words_style = TypeStyle {
                weight: Weight::Regular,
                ..text::CAPTION
            };
            let words = label(mtm, "", words_style, Face::Ui, Color::Ink3);
            body.addSubview(&key);
            body.addSubview(&words);
            KeyHintViews { key, words }
        })
        .collect();

    CommandViews {
        dim,
        scrim,
        host,
        panel,
        body,
        icon,
        icon_name: std::cell::Cell::new("magnifyingglass"),
        site,
        site_shown: ShownFavicon::default(),
        suffix,
        field,
        separator,
        results,
        rows,
        headers,
        foot_rule,
        keys,
        alt: false,
        hints: false,
        announced: String::new(),
        watch: None,
        controller: Weak::from(controller),
        layout: ListLayout::default(),
        shown: false,
        completion: String::new(),
    }
}

fn build_row(mtm: MainThreadMarker, results: &EventView) -> ResultViews {
    // Concentric with the card: its radius less the inset the rows sit at.
    let root = Surface::new(mtm, Fill::Result { selected: false }, radius::CONTROL);
    let badge = Surface::new(mtm, Fill::Badge, BADGE_RADIUS);
    let letter = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink);
    center_text(&letter);
    place_label(&letter, 0.0, ROW_BADGE, ROW_BADGE);
    badge.addSubview(&letter);
    let favicon = NSImageView::initWithFrame(
        NSImageView::alloc(mtm),
        ns_rect(Rect::new(0.0, 0.0, ROW_BADGE, ROW_BADGE)),
    );
    favicon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    favicon.setHidden(true);
    badge.addSubview(&favicon);
    root.addSubview(&badge);
    let glyph = symbol_view(mtm, "", text::BODY.size, Weight::Regular, Color::Ink3);
    glyph.setHidden(true);
    root.addSubview(&glyph);
    let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
    let detail = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    let note = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    note.setAlignment(objc2_app_kit::NSTextAlignment::Right);
    root.addSubview(&title);
    root.addSubview(&detail);
    root.addSubview(&note);
    root.setHidden(true);
    results.addSubview(&root);
    ResultViews {
        root,
        badge,
        letter,
        favicon,
        shown: ShownFavicon::default(),
        glyph,
        glyph_name: std::cell::Cell::new(""),
        glyph_key: std::cell::Cell::new(""),
        lead: false,
        title,
        marked: std::cell::RefCell::default(),
        detail,
        note,
        agent: false,
        note_agent: false,
    }
}
