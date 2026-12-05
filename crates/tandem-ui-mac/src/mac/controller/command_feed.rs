//! What reaches the command bar from other threads, and the inline completion.
//!
//! Typing updates the bar at once from what it already knows. History rows and
//! search suggestions are asked for on background workers in `mac::latest`.
//! Their answers come back on the main thread and are dropped if the input has
//! moved on. Nothing here blocks a keystroke.

use objc2_foundation::NSRange;

use super::*;
use crate::mac::input_field::keep_one_line;
use crate::mac::latest::with_workers;

impl State {
    /// The command bar's text changed: the human typed, pasted or deleted.
    pub(super) fn command_text_changed(&mut self) {
        let cv = &mut self.ui.command;
        // Typing replaced or removed the selected completion, so the field
        // now holds only what the human wrote.
        cv.completion.clear();
        keep_one_line(&cv.field);
        let query = cv.field.stringValue().to_string();
        self.command.set_query(query, &self.browser);
        self.render(0.0);
    }

    /// Shows the model's inline completion in the field, selected after the
    /// typed text. Leaves the field alone if the human has moved on since.
    pub(super) fn sync_autofill(&mut self) {
        let cv = &mut self.ui.command;
        let want = self.command.autofill().unwrap_or_default();
        if cv.completion == want {
            return;
        }
        let typed = self.command.query();
        let shown = format!("{typed}{}", cv.completion);
        if cv.field.stringValue().to_string() != shown {
            return;
        }
        let editor = cv.field.currentEditor();
        if !cv.completion.is_empty()
            && let Some(editor) = &editor
            && editor.selectedRange().length == 0
        {
            // The human took the completion with an arrow key. Keep it.
            return;
        }
        cv.field
            .setStringValue(&NSString::from_str(&format!("{typed}{want}")));
        let start = typed.encode_utf16().count();
        let length = want.encode_utf16().count();
        if let Some(editor) = editor {
            editor.setSelectedRange(NSRange::new(start, length));
        }
        tracing::trace!(completion = want, "inline completion");
        want.clone_into(&mut cv.completion);
    }

    fn history_rows_arrived(&mut self, answer: crate::model::command::HistoryAnswer) {
        if !self.command.is_open() {
            return;
        }
        self.command.history_arrived(answer, &self.browser);
        self.render(0.0);
    }

    fn suggestions_arrived(&mut self, query: &str, list: Vec<String>) {
        if !self.command.is_open() {
            return;
        }
        tracing::trace!(query, count = list.len(), "suggestions arrived");
        self.command.suggestions_arrived(query, list, &self.browser);
        self.render(0.0);
    }
}

impl ChromeController {
    /// Starts the history lookup and suggestion fetch the command bar's input
    /// needs, if it has not asked for them yet.
    pub(super) fn feed_command(&self) {
        let Some((lookup, suggest)) = self.with_state(|s| {
            (
                s.command.take_history_lookup(),
                s.command.take_suggestion_request(),
            )
        }) else {
            return;
        };
        if lookup.is_none() && suggest.is_none() {
            return;
        }
        let weak = Weak::from(self);
        with_workers(|workers| {
            match (lookup, &workers.history) {
                (Some(job), Some(worker)) => {
                    let weak = weak.clone();
                    worker.submit(job, move |answer| {
                        if let (Some(answer), Some(this)) = (answer, weak.load()) {
                            this.with_state(|s| s.history_rows_arrived(answer));
                        }
                    });
                }
                // No worker thread: read here rather than show no history.
                (Some((store, query)), None) => {
                    let answer = query.run(&store);
                    self.with_state(|s| s.history_rows_arrived(answer));
                }
                (None, _) => {}
            }
            if let (Some(job), Some(worker)) = (suggest, &workers.suggest) {
                worker.submit(job, move |answer| {
                    if let (Some((query, list)), Some(this)) = (answer, weak.load()) {
                        this.with_state(|s| s.suggestions_arrived(&query, list));
                    }
                });
            }
        });
    }
}
