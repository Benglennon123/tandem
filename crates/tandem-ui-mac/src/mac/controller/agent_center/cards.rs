//! The cards in the agent column: one per tab it holds, quiet notes where a
//! section is empty, and the rules per-site rules will fill.

use objc2::rc::Retained;
use objc2::{AllocAnyThread, MainThreadOnly};
use objc2_app_kit::{NSImage, NSImageScaling, NSImageView};
use objc2_foundation::NSData;
use tandem_core::TabId;

use super::super::rows::{BADGE_RADIUS, STATUS_DOT};
use super::body::{Column, rect};
use super::chip::{Chip, ChipLook};
use super::{AgentsAction, AgentsView};
use crate::mac::style::{breathe, center_text, label, place_label, text_width};
use crate::mac::views::{Fill, Outline};
use crate::model::agent_center::{SiteRule, TabAction};
use crate::tokens::agents_page::{ACTION, ICON};
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, space, text};

/// What a tab card shows.
pub(super) struct TabCard<'a> {
    pub(super) tab: TabId,
    pub(super) state: &'a str,
    pub(super) waiting: bool,
    pub(super) latest: Option<&'a str>,
    pub(super) working: bool,
    pub(super) action: Option<TabAction>,
}

/// Room inside a card's edges.
const PAD: f64 = space::S16;

/// A card for a tab the agent holds: its icon, title and host, the agent's latest
/// step in mono, and Go to with the tab's action at the right.
pub(super) fn tab_card(col: &Column<'_>, card: &TabCard<'_>, view: &AgentsView<'_>) {
    let w = col.width;
    let top = col.y();
    let height = PAD + text::BODY.line + space::S4 + text::SMALL.line + PAD;
    let edge = if card.waiting {
        Color::NeedsYou
    } else {
        Color::Rule
    };
    let tile = col.surface(rect(0.0, top, w, height), Fill::Clear, radius::ROW);
    tile.set_outline(Some(Outline {
        color: edge,
        width: HAIRLINE,
    }));

    let label_of = (view.tab)(card.tab).unwrap_or_default();
    icon(col, &label_of, PAD, top + (height - ICON) / 2.0);

    // The buttons, right to left, centred on the card.
    let chip_y = top + ((height - ACTION) / 2.0).round();
    let mut right = w - PAD;
    let mut add = |words: &str, look: ChipLook, act: AgentsAction| {
        let chip = Chip::new(col.view().mtm(), col.view(), words, look, true);
        right -= chip.width();
        chip.place(right, chip_y, ACTION);
        col.press(&chip.tile, act);
        right -= space::S8;
    };
    match card.action {
        Some(TabAction::HandBack) => {
            let look = if card.waiting {
                ChipLook::Strong
            } else {
                ChipLook::Outline
            };
            add("Hand back", look, AgentsAction::HandBack(card.tab));
        }
        Some(TabAction::TakeOver) => add(
            "Take over",
            ChipLook::Outline,
            AgentsAction::TakeOver(card.tab),
        ),
        None => {}
    }
    add("Go to", ChipLook::Outline, AgentsAction::GoTo(card.tab));

    let x = PAD + ICON + space::S12;
    let room = (right - space::S8 - x).max(0.0);
    let title = if label_of.title.trim().is_empty() {
        label_of.host.as_str()
    } else {
        label_of.title.as_str()
    };
    let medium = TypeStyle {
        weight: Weight::Medium,
        ..text::BODY
    };
    let y = top + PAD;
    let field = col.text_at(title, (x, y, room), medium, Face::Ui, Color::Ink);
    let used = text_width(&field).min(room);
    field.setFrame(rect(x, y, used, medium.line));
    if !label_of.host.is_empty() && title != label_of.host {
        let hx = x + used + space::S8;
        col.text_at(
            &label_of.host,
            (hx, y + 1.0, (x + room - hx).max(0.0)),
            text::SMALL,
            Face::Ui,
            Color::Ink3,
        );
    }

    // The agent's voice: its latest step, in the accent while it works, or why it
    // waits, in `needs-you`.
    let (line, tint, dot) = match card.latest {
        _ if card.waiting => (card.state.to_owned(), Color::NeedsYou, true),
        Some(step) if card.working => (step.to_owned(), Color::Accent, true),
        Some(step) => (format!("{} · {step}", card.state), Color::Ink3, false),
        None if card.working => (card.state.to_owned(), Color::Accent, true),
        None => (card.state.to_owned(), Color::Ink3, false),
    };
    let ly = y + text::BODY.line + space::S4;
    let mut lx = x;
    if dot {
        let d = col.surface(
            rect(
                x,
                ly + ((text::SMALL.line - STATUS_DOT) / 2.0).round(),
                STATUS_DOT,
                STATUS_DOT,
            ),
            Fill::Status(tint),
            STATUS_DOT / 2.0,
        );
        breathe(&d, card.working && !card.waiting);
        lx += STATUS_DOT + space::S8;
    }
    col.text_at(
        &line,
        (lx, ly, (x + room - lx).max(0.0)),
        text::SMALL,
        Face::Mono,
        tint,
    );
    col.skip(height + space::S8);
}

/// The site's icon, or its letter on a badge, `ICON` square at `x`, `y`.
fn icon(col: &Column<'_>, tab: &super::TabLabel, x: f64, y: f64) {
    let mtm = col.view().mtm();
    let badge = col.surface(rect(x, y, ICON, ICON), Fill::Badge, BADGE_RADIUS);
    let image = tab.favicon.as_ref().and_then(|png| {
        let data = NSData::with_bytes(png);
        NSImage::initWithData(NSImage::alloc(), &data)
    });
    if let Some(image) = image {
        badge.set_fill(Fill::Clear);
        let view: Retained<NSImageView> =
            NSImageView::initWithFrame(NSImageView::alloc(mtm), rect(0.0, 0.0, ICON, ICON));
        view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        view.setImage(Some(&image));
        badge.addSubview(&view);
        return;
    }
    let letter = if tab.badge == '\0' {
        String::new()
    } else {
        tab.badge.to_string()
    };
    let field = label(mtm, &letter, text::CAPTION, Face::Ui, Color::Ink);
    center_text(&field);
    place_label(&field, 0.0, ICON, ICON);
    badge.addSubview(&field);
}

/// A quiet note where a section has nothing yet, on a `wash` panel.
pub(super) fn note(col: &Column<'_>, words: &str) {
    let height = text::SMALL.line + 2.0 * space::S12;
    col.surface(
        rect(0.0, col.y(), col.width, height),
        Fill::Result { selected: true },
        radius::ROW,
    );
    col.text_at(
        words,
        (PAD, col.y() + space::S12, col.width - 2.0 * PAD),
        text::SMALL,
        Face::Ui,
        Color::Ink3,
    );
    col.skip(height + space::S8);
}

/// A rule an agent follows on a site: the site, then the rule.
pub(super) fn rule(col: &Column<'_>, r: &SiteRule) {
    let medium = TypeStyle {
        weight: Weight::Medium,
        ..text::SMALL
    };
    let site = col.text(&r.site, 0.0, col.width, medium, Face::Ui, Color::Ink);
    let sw = text_width(&site);
    col.text(
        &r.text,
        sw + space::S12,
        col.width - sw - space::S12,
        text::SMALL,
        Face::Ui,
        Color::Ink2,
    );
    col.skip(text::SMALL.line + space::S8);
}
