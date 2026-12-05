//! Painting the command bar's list: the top hit, rows with their icons, the
//! group headers, the key hints along the foot, and the input's icon, which
//! shows where Return goes.

use std::sync::Arc;

use objc2::runtime::AnyObject;
use objc2_app_kit::{NSFontAttributeName, NSForegroundColorAttributeName};
use objc2_foundation::{NSMutableAttributedString, NSRange};

use super::super::rows::{BADGE_RADIUS, ROW_BADGE, show_favicon};
use super::super::*;
use super::build::{CommandViews, ResultViews};
use super::voice::announce;
use crate::model::CommandItem;
use crate::model::agents::status_line;
use crate::model::appearance::Tone;
use crate::model::command::{
    CommandAction, ListLayout, RowKind, alternate, detail, key_hints, lead_detail, marks,
};
use crate::model::history_rows::short_url;

/// Where a row's title starts: past the icon, level with the typed text.
const TITLE_X: f64 = space::S8 + text::HEADING.line + space::S12;
/// Widest note at the right of a row.
const MAX_NOTE: f64 = 200.0;
/// Narrowest detail worth showing after a title.
const MIN_DETAIL: f64 = 32.0;
/// Share of the room a title may take while detail follows it.
const TITLE_SHARE: f64 = 0.65;
/// Size of the top hit's icon.
const LEAD_BADGE: f64 = space::S24;

/// What a row's icon shows.
enum RowIcon {
    /// A symbol, for rows with no site.
    Glyph(&'static str),
    /// A site's icon, else its letter. `agent` inverts the letter's square.
    Site {
        png: Option<Arc<[u8]>>,
        letter: char,
        agent: bool,
    },
}

/// The text at a row's right: what Return does, or a quiet note.
struct Note {
    text: String,
    /// In the agent's voice, in this color.
    agent: Option<Color>,
}

impl State {
    /// Lays out and fills the list's rows, headers and foot inside a bar
    /// `width` wide. `top` is where the list starts.
    pub(super) fn paint_list(&mut self, width: f64, top: f64, layout: &ListLayout) {
        let items = self.command.items().to_vec();
        let query = self.command.query().to_owned();
        let selected = self.command.selected();
        let mode = self.command.mode().unwrap_or(CommandMode::NewTab);
        let alt = self.ui.command.alt;
        let urls = self.page_urls(&items);
        let icons: Vec<RowIcon> = items
            .iter()
            .zip(&urls)
            .map(|(item, url)| self.row_icon(item, url.as_deref()))
            .collect();
        let notes: Vec<Note> = items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let hint = (i == selected)
                    .then(|| alternate(item, mode).filter(|_| alt).unwrap_or(item.hint));
                self.note(item, hint)
            })
            .collect();
        self.request_icons(urls.iter().flatten().map(String::as_str));

        let mtm = self.mtm;
        let cv = &mut self.ui.command;
        for (i, header) in cv.headers.iter().enumerate() {
            let Some((y, words)) = layout.headers.get(i) else {
                header.setHidden(true);
                continue;
            };
            header.setHidden(false);
            set_text(header, words);
            let h = header.intrinsicContentSize().height.ceil();
            header.setFrame(ns_rect(Rect::new(
                space::S16,
                y + COMMAND_HEADER_HEIGHT - h - space::S4,
                width - 2.0 * space::S16,
                h,
            )));
        }
        let row_width = width - 2.0 * space::S8;
        for (i, row) in cv.rows.iter_mut().enumerate() {
            let (Some(item), Some(y), Some(icon), Some(note)) =
                (items.get(i), layout.rows.get(i), icons.get(i), notes.get(i))
            else {
                row.root.setHidden(true);
                continue;
            };
            row.root.setHidden(false);
            let lead = layout.lead && i == 0;
            let h = layout.row_height(i);
            row.root
                .setFrame(ns_rect(Rect::new(space::S8, *y, row_width, h)));
            row.root.set_fill(Fill::Result {
                selected: i == selected,
            });
            if row.lead != lead {
                row.lead = lead;
                let style = if lead {
                    TypeStyle {
                        weight: Weight::Medium,
                        ..text::BODY
                    }
                } else {
                    text::CAPTION
                };
                row.letter.setFont(Some(&font(mtm, style, Face::Ui)));
                row.badge
                    .set_radius(if lead { radius::CONTROL } else { BADGE_RADIUS });
            }
            paint_icon(row, icon, h);
            paint_row(mtm, row, item, &marks(&query, item), note, row_width, h);
        }
        let hints = match (cv.hints, items.is_empty()) {
            (true, false) => key_hints(mode),
            _ => &[],
        };
        paint_foot(cv, width, top + layout.height, hints);
        let typed = !query.trim().is_empty();
        paint_query_icon(cv, icons.get(selected).filter(|_| typed));
        let spoken = items
            .get(selected)
            .zip(notes.get(selected))
            .map(|(item, note)| {
                [item.title.as_str(), &detail(item), &note.text]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            });
        if let Some(spoken) = spoken
            && cv.announced != spoken
        {
            announce(&cv.field, &spoken);
            cv.announced = spoken;
        }
    }

    /// The icon a row shows: a symbol, or its site's icon or letter.
    fn row_icon(&self, item: &CommandItem, url: Option<&str>) -> RowIcon {
        if let Some(name) = item.kind.glyph() {
            return RowIcon::Glyph(name);
        }
        if let CommandAction::SwitchTab(id) = item.action
            && let Some(tab) = self.browser.tab(id)
        {
            return RowIcon::Site {
                png: self.shown_icon(tab),
                letter: tab.badge(),
                agent: tab.agent.is_some(),
            };
        }
        RowIcon::Site {
            png: url.and_then(|u| self.page_icon(u)),
            letter: letter(url.map_or(item.title.as_str(), |u| u), &item.title),
            agent: false,
        }
    }

    /// The page each row with no open tab stands for, for its site's icon.
    fn page_urls(&self, items: &[CommandItem]) -> Vec<Option<String>> {
        let closed = if items.iter().any(|i| i.kind == RowKind::Closed) {
            self.browser.closed_entries()
        } else {
            Vec::new()
        };
        items
            .iter()
            .map(|item| match (&item.action, item.kind) {
                (CommandAction::Open(url), RowKind::Page | RowKind::History) => Some(url.clone()),
                (CommandAction::Reopen(id), _) => {
                    closed.iter().find(|e| e.tab == *id).map(|e| e.url.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// What a row says at its right. The highlighted row says what Return
    /// does, its `hint`. Otherwise an agent's tab tells its status, a tab in
    /// another space names it, and an action shows its shortcut.
    fn note(&self, item: &CommandItem, hint: Option<&str>) -> Note {
        let quiet = |text: String| Note { text, agent: None };
        if let Some(hint) = hint {
            return quiet(hint.to_owned());
        }
        match (&item.action, item.kind) {
            (CommandAction::SwitchTab(id), _) => {
                let Some(tab) = self.browser.tab(*id) else {
                    return quiet(String::new());
                };
                if let Some(agent) = &tab.agent {
                    let tint = match self.agent_tone(agent) {
                        Tone::Alert => Color::NeedsYou,
                        Tone::Live => Color::Accent,
                        Tone::Quiet => Color::Ink3,
                    };
                    return Note {
                        text: status_line(agent),
                        agent: Some(tint),
                    };
                }
                let active = self.browser.active_space_index();
                match self.browser.space_index_of(*id) {
                    Some(i) if i != active => quiet(self.browser.spaces()[i].name().to_owned()),
                    _ => quiet(String::new()),
                }
            }
            (_, RowKind::Action) => quiet(item.subtitle.clone()),
            _ => quiet(String::new()),
        }
    }
}

/// The first letter or digit of a page's site, else of its title, upper case.
fn letter(url: &str, title: &str) -> char {
    short_url(url)
        .chars()
        .chain(title.chars())
        .find(|c| c.is_alphanumeric())
        .map_or('•', |c| c.to_uppercase().next().unwrap_or(c))
}

fn paint_icon(row: &ResultViews, icon: &RowIcon, h: f64) {
    let size = if row.lead { LEAD_BADGE } else { ROW_BADGE };
    let y = ((h - size) / 2.0).round();
    let x = space::S8 + ((text::HEADING.line - size) / 2.0).round();
    match icon {
        RowIcon::Glyph(name) => {
            row.badge.setHidden(true);
            row.glyph.setHidden(false);
            let glyph_size = if row.lead {
                text::TITLE.size
            } else {
                text::BODY.size
            };
            let key = if row.lead { "lead" } else { "" };
            if row.glyph_name.replace(name) != *name || row.glyph_key.replace(key) != key {
                row.glyph
                    .setImage(symbol(name, glyph_size, Weight::Regular).as_deref());
            }
            row.glyph.setFrame(ns_rect(Rect::new(x, y, size, size)));
        }
        RowIcon::Site { png, letter, agent } => {
            row.glyph.setHidden(true);
            row.badge.setHidden(false);
            row.badge.setFrame(ns_rect(Rect::new(x, y, size, size)));
            let inner = ns_rect(Rect::new(0.0, 0.0, size, size));
            row.favicon.setFrame(inner);
            place_label(&row.letter, 0.0, size, size);
            let shows = show_favicon(&row.favicon, &row.shown, png.as_ref());
            row.letter.setHidden(shows);
            set_text(&row.letter, &letter.to_string());
            let ink = if *agent { Color::Paper } else { Color::Ink };
            row.letter.setTextColor(Some(&color(ink)));
            row.badge.set_fill(match (shows, agent) {
                (true, _) => Fill::Clear,
                (false, true) => Fill::AgentBadge,
                (false, false) => Fill::Badge,
            });
        }
    }
}

/// Fills a row's title, detail and note and lays them out, in a row `h` high.
/// The note sits at the right. A row has its title after the icon and the
/// detail in what is left between them. The top hit stacks its detail under a
/// larger title.
fn paint_row(
    mtm: MainThreadMarker,
    row: &mut ResultViews,
    item: &CommandItem,
    marked: &[usize],
    note: &Note,
    width: f64,
    h: f64,
) {
    set_marked(mtm, row, &item.title, marked);
    let words = if row.lead {
        lead_detail(item)
    } else {
        detail(item)
    };
    set_text(&row.detail, &words);
    if row.agent != item.agent {
        row.agent = item.agent;
        let (face, tint) = if item.agent {
            (Face::Mono, Color::Accent)
        } else {
            (Face::Ui, Color::Ink3)
        };
        row.detail.setFont(Some(&font(mtm, text::SMALL, face)));
        row.detail.setTextColor(Some(&color(tint)));
    }
    set_text(&row.note, &note.text);
    let note_agent = note.agent.is_some();
    if row.note_agent != note_agent {
        row.note_agent = note_agent;
        let face = if note_agent { Face::Mono } else { Face::Ui };
        row.note.setFont(Some(&font(mtm, text::SMALL, face)));
    }
    row.note
        .setTextColor(Some(&color(note.agent.unwrap_or(Color::Ink3))));

    let end = width - space::S12;
    let note_w = if note.text.is_empty() {
        0.0
    } else {
        text_width(&row.note).min(MAX_NOTE)
    };
    row.note.setHidden(note_w == 0.0);
    place_label(&row.note, end - note_w, note_w, h);
    let room = if note_w > 0.0 {
        end - note_w - space::S8 - TITLE_X
    } else {
        end - TITLE_X
    };
    let has_detail = !row.detail.stringValue().is_empty();
    if row.lead {
        let title_h = row.title.intrinsicContentSize().height.ceil();
        let detail_h = if has_detail {
            row.detail.intrinsicContentSize().height.ceil()
        } else {
            0.0
        };
        let top = ((h - title_h - detail_h) / 2.0).round();
        row.title
            .setFrame(ns_rect(Rect::new(TITLE_X, top, room.max(0.0), title_h)));
        row.detail.setHidden(!has_detail);
        row.detail.setFrame(ns_rect(Rect::new(
            TITLE_X,
            top + title_h,
            room.max(0.0),
            detail_h,
        )));
        return;
    }
    let title_room = if has_detail { room * TITLE_SHARE } else { room };
    let title_w = text_width(&row.title).min(title_room).max(0.0);
    place_label(&row.title, TITLE_X, title_w, h);
    let detail_x = TITLE_X + title_w + space::S8;
    let detail_w = room - title_w - space::S8;
    row.detail.setHidden(!has_detail || detail_w < MIN_DETAIL);
    place_label(&row.detail, detail_x, detail_w, h);
}

/// Shows where Return goes in the input: the highlighted row's site icon or
/// symbol in place of the magnifier, once something is typed. A row with only
/// a letter keeps the magnifier.
fn paint_query_icon(cv: &CommandViews, icon: Option<&RowIcon>) {
    let (png, name) = match icon {
        Some(RowIcon::Site { png: Some(png), .. }) => (Some(png), "magnifyingglass"),
        Some(RowIcon::Glyph(name)) => (None, *name),
        _ => (None, "magnifyingglass"),
    };
    let shows = show_favicon(&cv.site, &cv.site_shown, png);
    cv.icon.setHidden(shows);
    if cv.icon_name.replace(name) != name {
        cv.icon
            .setImage(symbol(name, text::HEADING.size, Weight::Regular).as_deref());
    }
}

/// Shows `title` with the characters at `marked` in medium weight, so the
/// letters that matched what was typed stand out.
fn set_marked(mtm: MainThreadMarker, row: &ResultViews, title: &str, marked: &[usize]) {
    {
        let shown = row.marked.borrow();
        if shown.0 == title && shown.1 == marked && shown.2 == row.lead {
            return;
        }
    }
    row.marked
        .replace((title.to_owned(), marked.to_vec(), row.lead));
    let style = if row.lead { text::TITLE } else { text::BODY };
    let string = NSMutableAttributedString::initWithString(
        NSMutableAttributedString::alloc(),
        &NSString::from_str(title),
    );
    let regular = font(
        mtm,
        TypeStyle {
            weight: Weight::Regular,
            ..style
        },
        Face::Ui,
    );
    let medium = font(
        mtm,
        TypeStyle {
            weight: Weight::Medium,
            ..style
        },
        Face::Ui,
    );
    let ink = color(Color::Ink);
    let whole = NSRange::new(0, title.encode_utf16().count());
    let (regular, medium, ink): (&AnyObject, &AnyObject, &AnyObject) = (&regular, &medium, &ink);
    // SAFETY: a font goes with the font key and a color with the color key,
    // and every range lies inside the string.
    unsafe {
        string.addAttribute_value_range(NSFontAttributeName, regular, whole);
        string.addAttribute_value_range(NSForegroundColorAttributeName, ink, whole);
        for range in utf16_runs(title, marked) {
            string.addAttribute_value_range(NSFontAttributeName, medium, range);
        }
    }
    row.title.setAttributedStringValue(&string);
}

/// The runs of `marked` character indices in `text`, as UTF-16 ranges.
fn utf16_runs(text: &str, marked: &[usize]) -> Vec<NSRange> {
    let mut runs: Vec<NSRange> = Vec::new();
    let mut offset = 0;
    for (i, c) in text.chars().enumerate() {
        let len = c.len_utf16();
        if marked.contains(&i) {
            match runs.last_mut() {
                Some(run) if run.location + run.length == offset => run.length += len,
                _ => runs.push(NSRange::new(offset, len)),
            }
        }
        offset += len;
    }
    runs
}

/// The hairline and key hints along the bar's foot, under the list at `top`.
fn paint_foot(cv: &CommandViews, width: f64, top: f64, hints: &[(&str, &str)]) {
    cv.foot_rule.setHidden(hints.is_empty());
    cv.foot_rule
        .setFrame(ns_rect(Rect::new(0.0, top, width, HAIRLINE)));
    let mut x = space::S16;
    let top = top + HAIRLINE;
    for (i, views) in cv.keys.iter().enumerate() {
        let hint = hints.get(i);
        views.key.setHidden(hint.is_none());
        views.words.setHidden(hint.is_none());
        let Some((key, words)) = hint else { continue };
        set_text(&views.key, key);
        set_text(&views.words, words);
        let key_w = text_width(&views.key);
        let words_w = text_width(&views.words);
        place_in(&views.key, x, top, key_w);
        x += key_w + space::S4;
        place_in(&views.words, x, top, words_w);
        x += words_w + space::S16;
    }
}

/// Centres a label in the foot's line, which starts at `top`.
fn place_in(label: &NSTextField, x: f64, top: f64, width: f64) {
    let h = label.intrinsicContentSize().height.ceil();
    label.setFrame(ns_rect(Rect::new(
        x,
        top + ((COMMAND_FOOTER_HEIGHT - h) / 2.0).round(),
        width,
        h,
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_join_neighbours_and_count_utf16() {
        let runs = utf16_runs("GitHub", &[0, 1, 2, 4]);
        assert_eq!(runs, vec![NSRange::new(0, 3), NSRange::new(4, 1)]);
        // An emoji takes two UTF-16 units.
        let runs = utf16_runs("😀ab", &[1, 2]);
        assert_eq!(runs, vec![NSRange::new(2, 2)]);
    }

    #[test]
    fn a_letter_comes_from_the_site() {
        assert_eq!(letter("https://www.github.com/x", "Hub"), 'G');
        assert_eq!(letter("", "docs"), 'D');
    }
}
