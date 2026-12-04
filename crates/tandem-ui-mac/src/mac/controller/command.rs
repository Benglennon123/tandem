//! The command bar: its views, its keys and what choosing a result does.

use super::*;

/// Corner radius of the command bar: a floating panel.
pub(super) const COMMAND_RADIUS: f64 = radius::SHEET;

/// Views for one command bar result.
pub(super) struct ResultViews {
    pub(super) root: Retained<Surface>,
    pub(super) title: Retained<NSTextField>,
    pub(super) subtitle: Retained<NSTextField>,
    pub(super) hint: Retained<NSTextField>,
    /// The subtitle is in the agent's voice now: mono, in the accent.
    pub(super) agent: bool,
}

/// The command bar's views.
pub(super) struct CommandViews {
    pub(super) scrim: Retained<EventView>,
    pub(super) host: Retained<Surface>,
    pub(super) panel: Retained<Surface>,
    pub(super) body: Retained<Surface>,
    pub(super) icon: Option<Retained<NSImageView>>,
    pub(super) field: Retained<NSTextField>,
    pub(super) separator: Retained<Surface>,
    pub(super) results: Retained<EventView>,
    pub(super) rows: Vec<ResultViews>,
    pub(super) shown: bool,
    /// The inline completion the field shows after the typed text, selected.
    pub(super) completion: String,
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
            CommandOutcome::Run(command) => self.deferred.push(command),
            CommandOutcome::Reopen(tab) => self.reopen_picked(tab),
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
                cv.scrim.setHidden(true);
                cv.host.setHidden(true);
                self.ui.window.makeFirstResponder(None);
                self.ahead_closed();
            }
            return;
        }

        let items = self.command.items();
        let frame = layout::command_bar_frame(chrome.content, items.len());
        let opening = !cv.shown;
        tracing::trace!(?frame, opening, items = items.len(), "command bar");
        cv.scrim.setFrame(self.ui.root.bounds());
        cv.host.setFrame(ns_rect(frame));
        let local = Rect::new(0.0, 0.0, frame.width, frame.height);
        cv.panel.setFrame(ns_rect(local));
        cv.body.setFrame(ns_rect(local));
        if let Some(icon) = &cv.icon {
            let size = text::TITLE.line;
            icon.setFrame(ns_rect(Rect::new(
                space::S16,
                (COMMAND_INPUT_HEIGHT - size) / 2.0,
                size,
                size,
            )));
        }
        let field_x = space::S16 + text::TITLE.line + space::S12;
        place_label(
            &cv.field,
            field_x,
            frame.width - field_x - space::S16,
            COMMAND_INPUT_HEIGHT,
        );
        cv.separator.setHidden(items.is_empty());
        cv.separator.setFrame(ns_rect(Rect::new(
            0.0,
            COMMAND_INPUT_HEIGHT,
            frame.width,
            HAIRLINE,
        )));
        cv.results.setFrame(ns_rect(Rect::new(
            0.0,
            COMMAND_INPUT_HEIGHT + HAIRLINE,
            frame.width,
            frame.height - COMMAND_INPUT_HEIGHT - HAIRLINE,
        )));

        let selected = self.command.selected();
        for (i, row) in cv.rows.iter_mut().enumerate() {
            let Some(item) = items.get(i) else {
                row.root.setHidden(true);
                continue;
            };
            row.root.setHidden(false);
            #[allow(clippy::cast_precision_loss)]
            let y = COMMAND_LIST_PAD + i as f64 * COMMAND_ROW_HEIGHT;
            let width = frame.width - 2.0 * space::S8;
            row.root
                .setFrame(ns_rect(Rect::new(space::S8, y, width, COMMAND_ROW_HEIGHT)));
            row.root.set_fill(Fill::Result {
                selected: i == selected,
            });
            set_text(&row.title, &item.title);
            set_text(&row.subtitle, &item.subtitle);
            if row.agent != item.agent {
                row.agent = item.agent;
                let (face, tint) = if item.agent {
                    (Face::Mono, Color::Accent)
                } else {
                    (Face::Ui, Color::Ink2)
                };
                row.subtitle
                    .setFont(Some(&font(self.mtm, text::SMALL, face)));
                row.subtitle.setTextColor(Some(&color(tint)));
            }
            set_text(&row.hint, item.hint);
            row.hint.setHidden(i != selected);
            let hint_w = 100.0;
            let text_w = width - 2.0 * space::S12 - hint_w - space::S8;
            let (title_h, sub_h) = (text::BODY.line, text::SMALL.line);
            let top = ((COMMAND_ROW_HEIGHT - title_h - sub_h) / 2.0).round();
            row.title
                .setFrame(ns_rect(Rect::new(space::S12, top, text_w, title_h)));
            row.subtitle
                .setFrame(ns_rect(Rect::new(space::S12, top + title_h, text_w, sub_h)));
            row.subtitle.setHidden(item.subtitle.is_empty());
            place_label(
                &row.hint,
                width - space::S12 - hint_w,
                hint_w,
                COMMAND_ROW_HEIGHT,
            );
        }

        if opening {
            cv.shown = true;
            cv.completion.clear();
            cv.field
                .setPlaceholderString(Some(&NSString::from_str(self.command.placeholder())));
            cv.field
                .setStringValue(&NSString::from_str(self.command.query()));
            cv.scrim.setHidden(false);
            cv.host.setHidden(false);
            cv.host.setAlphaValue(0.0);
            let host = cv.host.clone();
            animate(FADE_DURATION, || host.setAlphaValue(1.0));
            self.ui.window.makeFirstResponder(Some(&cv.field));
            // Cmd+L selects the whole URL so typing replaces it.
            // SAFETY: selectText: accepts a nil sender.
            unsafe { cv.field.selectText(None) };
        }
        self.sync_autofill();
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

pub(super) fn build_command(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> CommandViews {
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
        text::TITLE.size,
        Weight::Medium,
        Color::Ink2,
    );
    body.addSubview(&icon);
    let icon = Some(icon);

    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setFont(Some(&font(mtm, text::TITLE, Face::Ui)));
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

    let separator = Surface::new(mtm, Fill::Separator, 0.0);
    body.addSubview(&separator);

    let results = EventView::new(mtm, Source::Results, true, false);
    results.set_handler(handler(controller));
    results.track_pointer();
    body.addSubview(&results);

    let rows = (0..MAX_ITEMS)
        .map(|_| {
            let root = Surface::new(mtm, Fill::Result { selected: false }, radius::ROW);
            let title_style = TypeStyle {
                weight: Weight::Medium,
                ..text::BODY
            };
            let title = label(mtm, "", title_style, Face::Ui, Color::Ink);
            let subtitle = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
            let hint = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
            hint.setAlignment(objc2_app_kit::NSTextAlignment::Right);
            root.addSubview(&title);
            root.addSubview(&subtitle);
            root.addSubview(&hint);
            root.setHidden(true);
            results.addSubview(&root);
            ResultViews {
                root,
                title,
                subtitle,
                hint,
                agent: false,
            }
        })
        .collect();

    CommandViews {
        scrim,
        host,
        panel,
        body,
        icon,
        field,
        separator,
        results,
        rows,
        shown: false,
        completion: String::new(),
    }
}
