//! What Return does with an inline completion, said in grey after it in the
//! input, as Spotlight does: "github.com — Switch to tab".

use super::super::*;

impl State {
    /// Shows the suffix while the input holds the completion and the top hit is
    /// highlighted. Hides it otherwise, or when there is no room.
    pub(super) fn sync_suffix(&mut self) {
        let shown = self.command.selected() == 0
            && self.ui.command.completion == self.command.autofill().unwrap_or_default()
            && !self.ui.command.completion.is_empty();
        let words = self.command.items().first().filter(|_| shown).map(|item| {
            let mode = self.command.mode().unwrap_or(CommandMode::NewTab);
            let alt = crate::model::command::alternate(item, mode).filter(|_| self.ui.command.alt);
            format!("— {}", alt.unwrap_or(item.hint))
        });
        let cv = &self.ui.command;
        let Some(words) = words else {
            cv.suffix.setHidden(true);
            return;
        };
        set_text(&cv.suffix, &words);
        let field = cv.field.frame();
        let x = field.origin.x + text_width(&cv.field) + space::S8;
        let room = field.origin.x + field.size.width - x;
        let width = text_width(&cv.suffix).min(room);
        cv.suffix.setHidden(width < space::S48);
        cv.suffix.setFrame(NSRect::new(
            NSPoint::new(x, field.origin.y),
            NSSize::new(width.max(0.0), field.size.height),
        ));
    }
}
