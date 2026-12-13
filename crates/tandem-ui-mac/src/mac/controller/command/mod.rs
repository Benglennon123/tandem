//! The command bar: its views, its keys and what choosing a result does.

mod build;
mod keys;
mod paint;
mod suffix;
mod voice;

use std::cell::Cell;

use super::*;
use crate::mac::style::reduce_motion;
use crate::model::command::{ListLayout, has_lead, headers, shows_key_hints};
use crate::tokens::motion;

pub(super) use self::build::{CommandViews, build_command};

/// Size of the site icon that stands in for the input's magnifier.
const QUERY_SITE: f64 = 22.0;

thread_local! {
    /// Times the bar opened this launch, in any window, for the key hints.
    static OPENS: Cell<u32> = const { Cell::new(0) };
}

impl State {
    /// Opens the command bar, telling it first whether the active tab's site blocks
    /// ads, so it can offer to turn that off or on.
    pub(super) fn open_command(&mut self, mode: CommandMode) {
        let blocking = self
            .browser
            .active_tab()
            .and_then(|t| self.content.site_blocking(t));
        self.command.set_site_blocking(blocking);
        self.command.open(mode, &self.browser);
    }

    pub(super) fn apply_outcome(&mut self, outcome: CommandOutcome) {
        let picked = match &outcome {
            CommandOutcome::SwitchTab(_) => "switch_tab",
            CommandOutcome::OpenNewTab(_) => "open_tab",
            CommandOutcome::Navigate { .. } => "navigate",
            CommandOutcome::Run(_) => "run",
            CommandOutcome::Reopen(_) => "reopen",
            CommandOutcome::OpenBackground(_) => "open_background",
        };
        tandem_telemetry::record(tandem_telemetry::Event::CommandBarPicked { outcome: picked });
        match outcome {
            CommandOutcome::SwitchTab(tab) => {
                let _ = self.browser.activate(tab);
            }
            CommandOutcome::OpenNewTab(url) => {
                self.frames
                    .begin(&self.ui.root, tandem_responsiveness::Action::NewTab);
                self.open_from_command(url);
            }
            CommandOutcome::Navigate { tab, url } => {
                if self.browser.navigate(tab, url).is_ok()
                    && let Some(t) = self.browser.tab(tab)
                {
                    self.content.navigate(t);
                }
            }
            // Runs once the state is free, the same way the menu item does.
            CommandOutcome::Run(command) => self
                .deferred
                .push((command, tandem_telemetry::Via::CommandBar)),
            CommandOutcome::Reopen(tab) => self.reopen_picked(tab),
            CommandOutcome::OpenBackground(url) => {
                self.browser.record_typed(url.clone());
                let space = self.browser.active_space().id();
                if let Err(error) = self.browser.add_tab(space, Section::Tabs, url, "", false) {
                    tracing::warn!(%error, "could not open a tab in the background");
                }
            }
        }
    }

    /// Arrow keys, Return and Escape inside the command bar's text field.
    pub(super) fn command_key(&mut self, selector: Sel) -> bool {
        if selector == sel!(moveUp:) {
            self.command.move_selection(-1);
        } else if selector == sel!(moveDown:) || selector == sel!(insertTab:) {
            self.command.move_selection(1);
        } else if selector == sel!(insertNewline:) {
            if let Some(outcome) = self.command.choose() {
                self.apply_outcome(outcome);
            }
            self.render(ROWS_DURATION);
            return true;
        } else if selector == sel!(cancelOperation:) {
            self.command.close();
        } else if selector == sel!(deleteToBeginningOfLine:)
            && self.command.mode() == Some(CommandMode::History)
        {
            // Cmd+Delete removes the highlighted page from history.
            self.command.remove_selected(&self.browser);
        } else if selector == sel!(deleteToBeginningOfLine:)
            && let Some(tab) = self.command.selected_closed()
        {
            // And the highlighted tab from the closed list.
            self.forget_picked(tab);
            self.command.relist(&self.browser);
        } else {
            if is_delete(selector) {
                // The text view deletes next. That edit must not complete inline,
                // so a delete removes a completion instead of bringing it back.
                self.command.note_deletion();
            }
            return false;
        }
        self.render(0.0);
        true
    }

    pub(super) fn sync_command(&mut self, chrome: &ChromeLayout) {
        let open = self.command.is_open();
        let cv = &mut self.ui.command;
        if !open {
            if cv.shown {
                tracing::debug!("command bar closed");
                cv.shown = false;
                cv.alt = false;
                cv.watch = None;
                cv.announced.clear();
                cv.suffix.setHidden(true);
                cv.scrim.setHidden(true);
                cv.dim.setHidden(true);
                cv.host.setHidden(true);
                self.ui.window.makeFirstResponder(None);
                self.ahead_closed();
            }
            return;
        }

        let opening = !cv.shown;
        if opening {
            cv.hints = shows_key_hints(OPENS.with(|n| {
                n.set(n.get().saturating_add(1));
                n.get()
            }));
        }
        let mode = self.command.mode().unwrap_or(CommandMode::NewTab);
        let query = self.command.query();
        let layout = ListLayout::new(
            &headers(self.command.items(), mode, query),
            has_lead(mode, query),
        );
        let frame = layout::command_bar_frame(chrome.content, layout.height, cv.hints);
        tracing::trace!(?frame, opening, rows = layout.rows.len(), "command bar");
        cv.scrim.setFrame(self.ui.root.bounds());
        cv.dim.setFrame(ns_rect(chrome.content));
        cv.host.setFrame(ns_rect(frame));
        let local = Rect::new(0.0, 0.0, frame.width, frame.height);
        cv.panel.setFrame(ns_rect(local));
        cv.body.setFrame(ns_rect(local));
        let size = text::HEADING.line;
        let icon = Rect::new(space::S16, (COMMAND_INPUT_HEIGHT - size) / 2.0, size, size);
        cv.icon.setFrame(ns_rect(icon));
        let site = QUERY_SITE;
        cv.site.setFrame(ns_rect(Rect::new(
            icon.x + (size - site) / 2.0,
            icon.y + (size - site) / 2.0,
            site,
            site,
        )));
        let field_x = space::S16 + size + space::S12;
        place_label(
            &cv.field,
            field_x,
            frame.width - field_x - space::S16,
            COMMAND_INPUT_HEIGHT,
        );
        let list_top = COMMAND_INPUT_HEIGHT + HAIRLINE;
        cv.separator.setHidden(layout.rows.is_empty());
        cv.separator.setFrame(ns_rect(Rect::new(
            0.0,
            COMMAND_INPUT_HEIGHT,
            frame.width,
            HAIRLINE,
        )));
        cv.results.setFrame(ns_rect(Rect::new(
            0.0,
            list_top,
            frame.width,
            layout.height,
        )));
        self.paint_list(frame.width, list_top, &layout);
        let cv = &mut self.ui.command;
        cv.layout = layout;

        if opening {
            cv.shown = true;
            cv.watch = keys::watch(&cv.controller);
            cv.completion.clear();
            cv.field
                .setPlaceholderString(Some(&NSString::from_str(self.command.placeholder())));
            cv.field
                .setStringValue(&NSString::from_str(self.command.query()));
            cv.scrim.setHidden(false);
            cv.host.setHidden(false);
            cv.dim.setHidden(false);
            cv.dim.setAlphaValue(0.0);
            cv.host.setAlphaValue(0.0);
            // The card drops into place as it fades in. With Reduce Motion it
            // only fades.
            if !reduce_motion() {
                cv.host.setFrame(ns_rect(Rect::new(
                    frame.x,
                    frame.y - space::S8,
                    frame.width,
                    frame.height,
                )));
            }
            let (host, dim) = (cv.host.clone(), cv.dim.clone());
            animate(FADE_DURATION, || dim.setAlphaValue(1.0));
            animate(motion::BASE, || {
                host.setAlphaValue(1.0);
                host.setFrame(ns_rect(frame));
            });
            self.ui.window.makeFirstResponder(Some(&cv.field));
            // Cmd+L selects the whole URL so typing replaces it.
            // SAFETY: selectText: accepts a nil sender.
            unsafe { cv.field.selectText(None) };
        }
        self.sync_autofill();
        self.sync_suffix();
        self.follow_ahead();
    }
}

/// True for the text view commands that delete text.
fn is_delete(selector: Sel) -> bool {
    [
        sel!(deleteBackward:),
        sel!(deleteForward:),
        sel!(deleteWordBackward:),
        sel!(deleteWordForward:),
        sel!(deleteToBeginningOfLine:),
        sel!(deleteToEndOfLine:),
        sel!(deleteBackwardByDecomposingPreviousCharacter:),
    ]
    .contains(&selector)
}
