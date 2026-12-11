//! Draws the page's rows, built again after each change.

use objc2::rc::Retained;
use objc2::{Message, msg_send};
use objc2_app_kit::{
    NSButton, NSForegroundColorAttributeName, NSLineBreakMode, NSTextField, NSView,
};
use objc2_foundation::{NSMutableAttributedString, NSPoint, NSRange, NSRect, NSSize, NSString};

use super::super::{BODY_WIDTH, Bound, CONTROL_HEIGHT, Cx, Flipped, place_text, push_button};
use super::Press;
use crate::mac::CoverHost;
use crate::mac::prompt::{PromptSite, site_tile};
use crate::mac::style::{color, set_text, symbol_view};
use crate::mac::views::{Fill, Surface};
use crate::model::password_save;
use crate::model::passwords::{Copied, DOTS, Login, NeverSite, PasswordsPage, Row};
use crate::tokens::passwords::{LABEL, ROW, TILE};
use crate::tokens::{Color, Weight, radius, space, text};

/// Where a row's words start.
const WORDS: f64 = space::S12 + TILE + space::S12;

/// The rows on screen and the targets of their buttons, which hold them only weakly.
#[derive(Default)]
pub(super) struct Built {
    views: Vec<Retained<NSView>>,
    _bound: Vec<Bound>,
}

impl Built {
    /// Takes the rows off the page.
    pub(super) fn clear(&mut self) {
        for view in self.views.drain(..) {
            view.removeFromSuperview();
        }
    }
}

/// Builds rows top down into `into`.
pub(super) struct Builder<'a> {
    cx: &'a Cx,
    host: &'a CoverHost,
    into: &'a NSView,
    press: &'a dyn Fn(Press) -> Box<dyn Fn()>,
    built: Built,
    y: f64,
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

/// Draws a push button's title in `tint`. Its content tint colors only an image.
fn tint_title(button: &NSButton, tint: Color) {
    let title = NSMutableAttributedString::from_attributed_nsstring(&button.attributedTitle());
    let whole = NSRange::new(0, title.length());
    // SAFETY: a foreground color attribute takes an NSColor, and the range is the string.
    unsafe {
        title.addAttribute_value_range(NSForegroundColorAttributeName, &color(tint), whole);
    }
    button.setAttributedTitle(&title);
}

impl<'a> Builder<'a> {
    pub(super) fn new(
        cx: &'a Cx,
        host: &'a CoverHost,
        into: &'a NSView,
        y: f64,
        press: &'a dyn Fn(Press) -> Box<dyn Fn()>,
    ) -> Self {
        Self {
            cx,
            host,
            into,
            press,
            built: Built::default(),
            y,
        }
    }

    /// What was built, and where it ends.
    pub(super) fn finish(self) -> (Built, f64) {
        (self.built, self.y)
    }

    fn add(&mut self, view: &NSView) {
        self.into.addSubview(view);
        self.built.views.push(view.retain());
    }

    fn button(&mut self, title: &str, press: Press) -> Retained<NSButton> {
        let (button, bound) = push_button(self.cx.mtm, title, (self.press)(press));
        self.built._bound.push(bound);
        button
    }

    /// Places `buttons` right to left in `parent`, centred on `mid`. Returns the left
    /// edge of the last.
    fn place(&self, parent: &NSView, buttons: &[Retained<NSButton>], mid: f64) -> f64 {
        let mut right = BODY_WIDTH - space::S12;
        for button in buttons.iter().rev() {
            let width = button.fittingSize().width.ceil();
            right -= width;
            button.setFrame(rect(
                right,
                mid - CONTROL_HEIGHT / 2.0,
                width,
                CONTROL_HEIGHT,
            ));
            parent.addSubview(button);
            right -= space::S8;
        }
        right
    }

    /// A line of text that keeps its start when it is too long.
    fn line(&self, s: &str, small: bool) -> Retained<NSTextField> {
        let field = if small {
            self.cx.label(s, text::SMALL, Color::Ink2)
        } else {
            self.cx.label(s, text::BODY, Color::Ink)
        };
        field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        field
    }

    /// A paragraph of its own. `gap` is the space after it.
    pub(super) fn paragraph(&mut self, s: &str, tint: Color, small: bool, gap: f64) {
        let style = if small { text::SMALL } else { text::BODY };
        let field = self.cx.paragraph(s, style, tint);
        let y = self.y;
        self.add(&field);
        self.y += place_text(&field, 0.0, y, BODY_WIDTH) + gap;
    }

    /// A line in the title style.
    pub(super) fn title(&mut self, s: &str) {
        let field = self.cx.label(s, text::TITLE, Color::Ink);
        let y = self.y;
        self.add(&field);
        self.y += place_text(&field, 0.0, y, BODY_WIDTH) + space::S4;
    }

    /// A button of its own, on the left.
    pub(super) fn lone_button(&mut self, title: &str, press: Press) {
        let button = self.button(title, press);
        let width = button.fittingSize().width.ceil();
        button.setFrame(rect(0.0, self.y, width, CONTROL_HEIGHT));
        self.add(&button);
        self.y += CONTROL_HEIGHT;
    }

    /// The site's icon if tandem already has it, or its letter. Never fetched here: that
    /// would tell every saved site at once that the human looked.
    fn tile(&self, parent: &NSView, origin: &str, site: &str) {
        let site = PromptSite {
            icon: self.host.site_icon(origin),
            letter: password_save::letter(site),
        };
        let tile = site_tile(self.cx.mtm, &site);
        tile.setFrameOrigin(NSPoint::new(space::S12, (ROW - TILE) / 2.0));
        parent.addSubview(&tile);
    }

    /// One row of the list.
    pub(super) fn row(&mut self, row: &Row, page: &PasswordsPage, now: std::time::Instant) {
        match row {
            Row::Login(login) => self.login(login, None),
            Row::Open(login) => self.login(login, Some((page, now))),
            Row::Deleted(login) => self.deleted(login),
            Row::Never(site) => self.never(site),
        }
    }

    fn login(&mut self, login: &Login, open: Option<(&PasswordsPage, std::time::Instant)>) {
        let mtm = self.cx.mtm;
        let (site, name) = (login.site(), login.name());
        let card = Surface::new(
            mtm,
            Fill::Result {
                selected: open.is_some(),
            },
            radius::ROW,
        );
        let head = Flipped::new(mtm);
        head.setFrame(rect(0.0, 0.0, BODY_WIDTH, ROW));
        self.tile(&head, &login.origin, &site);
        let chevron = if open.is_some() {
            "chevron.up"
        } else {
            "chevron.down"
        };
        let end = BODY_WIDTH - space::S12 - space::S12;
        let arrow = symbol_view(
            mtm,
            chevron,
            text::CAPTION.size,
            Weight::Medium,
            Color::Ink3,
        );
        arrow.setFrame(rect(end, (ROW - space::S12) / 2.0, space::S12, space::S12));
        head.addSubview(&arrow);
        let top = ((ROW - text::BODY.line - text::SMALL.line) / 2.0).round();
        let width = end - space::S16 - WORDS;
        let title = self.line(&site, false);
        title.setFrame(rect(WORDS, top, width, text::BODY.line));
        head.addSubview(&title);
        let under = self.line(&name, true);
        under.setFrame(rect(WORDS, top + text::BODY.line, width, text::SMALL.line));
        head.addSubview(&under);
        card.addSubview(&head);
        // A clear button over the whole head, so it takes the pointer, the keyboard and
        // VoiceOver as any button does.
        let hit = self.button("", Press::Open(login.id));
        hit.setTransparent(true);
        hit.setFrame(rect(0.0, 0.0, BODY_WIDTH, ROW));
        let spoken = NSString::from_str(&format!("{site}, {name}"));
        // SAFETY: an NSAccessibility setter every view has, with the string it takes.
        let () = unsafe { msg_send![&*hit, setAccessibilityLabel: &*spoken] };
        card.addSubview(&hit);

        let mut height = ROW;
        if let Some((page, now)) = open {
            height = self.details(&card, login, page, now);
        }
        card.setFrame(rect(0.0, self.y, BODY_WIDTH, height));
        self.add(&card);
        self.y += height;
    }

    /// The username, the password and what to do with them. Returns the card's height.
    fn details(
        &mut self,
        card: &NSView,
        login: &Login,
        page: &PasswordsPage,
        now: std::time::Instant,
    ) -> f64 {
        const STEP: f64 = CONTROL_HEIGHT + space::S8;
        let copy = |what| {
            if page.just_copied() == Some(what) {
                "Copied"
            } else {
                "Copy"
            }
        };
        let mut mid = ROW + STEP / 2.0;

        let mut buttons = Vec::new();
        if !login.username.is_empty() {
            buttons.push(self.button(copy(Copied::Username), Press::CopyUsername));
        }
        let left = self.place(card, &buttons, mid);
        self.field(card, "Username", &login.name(), mid, left);
        mid += STEP;

        let shown = page.password();
        let show = if shown.is_some() { "Hide" } else { "Show" };
        let buttons = [
            self.button(show, Press::Show),
            self.button(copy(Copied::Password), Press::CopyPassword),
        ];
        let left = self.place(card, &buttons, mid);
        let value = self.field(card, "Password", shown.unwrap_or(DOTS), mid, left);
        // Other apps read the screen through Accessibility. macOS gives protected
        // content only to those the human trusts with it.
        // SAFETY: an NSAccessibility setter every view has, with the BOOL it takes.
        let () = unsafe { msg_send![&*value, setAccessibilityProtectedContent: true] };
        let mut extra = 0.0;
        if shown.is_some() {
            // In full, however long: a password cut short is no use.
            value.setSelectable(true);
            value.setLineBreakMode(NSLineBreakMode::ByCharWrapping);
            value.setUsesSingleLineMode(false);
            value.setMaximumNumberOfLines(0);
            let x = WORDS + LABEL;
            let top = mid - text::BODY.line / 2.0;
            let height = place_text(&value, x, top, (left - x).max(0.0));
            extra = (height - text::BODY.line).max(0.0);
        }
        mid += STEP + extra;

        let mut buttons = Vec::new();
        if page.unlocked(now) {
            buttons.push(self.button("Lock now", Press::Lock));
        }
        let delete = self.button("Delete", Press::Delete(login.id));
        tint_title(&delete, Color::Danger);
        buttons.push(delete);
        let left = self.place(card, &buttons, mid);
        let note = self.line(page.problem().unwrap_or_else(|| page.note(now)), true);
        if page.problem().is_some() {
            note.setTextColor(Some(&color(Color::Danger)));
        }
        note.setFrame(rect(
            WORDS,
            mid - text::SMALL.line / 2.0,
            (left - WORDS).max(0.0),
            text::SMALL.line,
        ));
        card.addSubview(&note);
        mid + STEP / 2.0 + space::S4
    }

    /// A name and its value on one line, up to `right`. Returns the value.
    fn field(
        &self,
        card: &NSView,
        name: &str,
        value: &str,
        mid: f64,
        right: f64,
    ) -> Retained<NSTextField> {
        let label = self.line(name, true);
        label.setFrame(rect(
            WORDS,
            mid - text::SMALL.line / 2.0,
            LABEL,
            text::SMALL.line,
        ));
        card.addSubview(&label);
        let x = WORDS + LABEL;
        let field = self.line("", false);
        set_text(&field, value);
        field.setFrame(rect(
            x,
            mid - text::BODY.line / 2.0,
            (right - x).max(0.0),
            text::BODY.line,
        ));
        card.addSubview(&field);
        field
    }

    fn deleted(&mut self, login: &Login) {
        let row = Flipped::new(self.cx.mtm);
        row.setFrame(rect(0.0, self.y, BODY_WIDTH, ROW));
        let undo = [self.button("Undo", Press::Undo(login.id))];
        let left = self.place(&row, &undo, ROW / 2.0);
        let words = if login.username.is_empty() {
            format!("Deleted the login for {}", login.site())
        } else {
            format!("Deleted {} on {}", login.name(), login.site())
        };
        let line = self.line(&words, false);
        line.setTextColor(Some(&color(Color::Ink2)));
        line.setFrame(rect(
            space::S12,
            ((ROW - text::BODY.line) / 2.0).round(),
            left - space::S12,
            text::BODY.line,
        ));
        row.addSubview(&line);
        self.add(&row);
        self.y += ROW;
    }

    fn never(&mut self, site: &NeverSite) {
        let row = Flipped::new(self.cx.mtm);
        row.setFrame(rect(0.0, self.y, BODY_WIDTH, ROW));
        let name = Login {
            id: 0,
            origin: site.origin.clone(),
            username: String::new(),
        }
        .site();
        self.tile(&row, &site.origin, &name);
        let remove = [self.button("Remove", Press::Unblock(site.realm.clone()))];
        let left = self.place(&row, &remove, ROW / 2.0);
        let line = self.line(&name, false);
        line.setFrame(rect(
            WORDS,
            ((ROW - text::BODY.line) / 2.0).round(),
            left - WORDS,
            text::BODY.line,
        ));
        row.addSubview(&line);
        self.add(&row);
        self.y += ROW;
    }
}
