//! The agent panel docked beside an agent's page: who drives the tab, the one
//! strong button that takes over or hands back, and the agent's steps.
//!
//! The panel is always Ink, a charcoal sheet in both appearances, so it reads
//! against any page. The page sheet narrows to make room for it, see
//! [`crate::model::layout::dock`]. Folded, it is a rail of icons with the open
//! button at its top, and a press anywhere on the rail opens it. The fold
//! button sits at the same spot open or folded, so it stays under the pointer.
//! ⌥⌘B does the same from the keyboard. The steps are drawn by `trail`, over
//! the panel's lower part.

pub(super) mod button;
pub(crate) mod mark;

use std::cell::{Cell, RefCell};

use self::button::{BUTTON, Button, Kind};
use self::mark::MarkView;
use super::*;
use crate::model::agent_mark::{mark_for, title_for};
use crate::model::command::tool_tip;
use crate::model::layout::{Dock, PanelSide, dock};
use crate::model::pill::{Part, Press, fold_x, hit, rail_spots};
use crate::tokens::agent_panel::{ACTION, PAD, RAIL, WIDTH};

/// The panel's views and what the pointer is doing to its controls.
/// Tells VoiceOver what the panel's buttons do, for `action` and `keep` from `agent`.
fn describe_buttons(pill: &PillViews, action: &str, keep: &str, agent: &str) {
    use crate::mac::access;
    use crate::mac::views::PressAt;
    use crate::model::access::panel;
    match panel::action(action, agent) {
        Some(a) => {
            access::apply(&pill.action.body, &a, PressAt::Middle);
            access::apply(&pill.action_icon.body, &a, PressAt::Middle);
        }
        None => {
            access::clear(&pill.action.body);
            access::clear(&pill.action_icon.body);
        }
    }
    for button in [&pill.keep, &pill.keep_icon] {
        match panel::action(keep, agent) {
            Some(a) => access::apply(&button.body, &a, PressAt::Middle),
            None => access::clear(&button.body),
        }
    }
    access::apply(&pill.fold.body, &panel::fold(), PressAt::Middle);
    access::apply(&pill.unfold.body, &panel::unfold(), PressAt::Middle);
    access::apply(&pill.replay.body, &panel::replay(), PressAt::Middle);
}

pub(super) struct PillViews {
    pub(super) host: Retained<EventView>,
    pub(super) body: Retained<Surface>,
    pub(super) dot: Retained<Surface>,
    /// The agent's own mark, for agents tandem knows.
    mark: MarkView,
    /// The agent's name.
    name: Retained<NSTextField>,
    /// What it is doing, in the state's color.
    status: Retained<NSTextField>,
    /// The agent's task in its own words, one line under the header.
    task: Retained<NSTextField>,
    /// Folds the open panel to a rail.
    fold: Button,
    /// Opens the panel from the rail, on `wash` so it reads at a glance.
    unfold: Button,
    /// "Take over" or "Hand back", across the panel.
    action: Button,
    /// The same, as an icon on the rail.
    action_icon: Button,
    /// "Keep control", so the agent cannot take the tab back, or "Unlock" on a
    /// kept tab. Beside the action.
    keep: Button,
    /// The same, as an icon on the rail.
    keep_icon: Button,
    /// A lock before the status while the human keeps the tab.
    lock: Retained<NSImageView>,
    /// Plays the agent's steps as a video. Shown once there are frames.
    pub(super) replay: Button,
    /// "Steps", heading the trail.
    steps: Retained<NSTextField>,
    /// How many steps.
    count: Retained<NSTextField>,
    /// The hairline under the action.
    rule: Retained<Surface>,
    spots: RefCell<Vec<(Part, Rect)>>,
    press: Cell<Press>,
    /// Where the panel went at the last render, and how it shows.
    pub(super) docked: Cell<Option<(Rect, Dock)>>,
}

/// The agent's mark in the open panel.
const MARK: f64 = 28.0;

/// The lock before a kept tab's status.
const LOCK: f64 = 11.0;

/// Top of "Take over" in the open panel.
const ACTION_TOP: f64 = 80.0;

/// Top of the steps in the open panel.
const STEPS_TOP: f64 = 172.0;

/// Width of the task in the open panel, across it inside its edges.
const TASK_WIDTH: f64 = WIDTH - PAD * 2.0;

impl State {
    /// The active agent tab's task, when its agent said one.
    fn agent_task(&self) -> Option<&str> {
        let agent = self.browser.active_tab()?.agent.as_ref()?;
        agent.task.as_deref()
    }

    /// How far the task pushes the action and the steps down: its lines, wrapped
    /// across the open panel, and the gap after them. 0 with no task.
    fn task_shift(&self) -> f64 {
        let Some(task) = self.agent_task() else {
            return 0.0;
        };
        let field = &self.ui.pill.task;
        set_text(field, task);
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(TASK_WIDTH, 1000.0));
        let height = field.cell().map_or(text::SMALL.line, |c| {
            c.cellSizeForBounds(bounds).height.ceil()
        });
        height + space::S8
    }

    /// Top of the steps in the open panel, under the task when there is one.
    pub(super) fn steps_top(&self) -> f64 {
        STEPS_TOP + self.task_shift()
    }

    /// True when the active tab shows the agent panel, open or folded.
    pub(super) fn has_agent_panel(&self) -> bool {
        self.wanted_dock().is_some()
    }

    /// How the active tab wants its panel: `None` on a tab no agent owns.
    fn wanted_dock(&self) -> Option<Dock> {
        self.browser.active_tab()?.agent.as_ref()?;
        if self.cover_open() {
            return None;
        }
        Some(if self.trail_open() {
            Dock::Open
        } else {
            Dock::Rail
        })
    }

    /// `chrome` with the page narrowed for the agent panel, if the active tab has one.
    pub(super) fn dock_agent(&self, chrome: ChromeLayout) -> ChromeLayout {
        let side = PanelSide::across_from(self.sidebar.side());
        let docked = dock(chrome, self.wanted_dock(), side);
        self.ui.pill.docked.set(docked.panel.zip(docked.dock));
        docked.chrome
    }

    /// The pointer did `kind` at `x`, `y` on the panel.
    pub(super) fn pill_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let pill = &self.ui.pill;
        let over = hit(&pill.spots.borrow(), x, y);
        let mut press = pill.press.get();
        let clicked = match kind {
            Pointer::Moved | Pointer::Dragged => {
                press.moved(over);
                None
            }
            Pointer::Exited => {
                press.left();
                None
            }
            Pointer::Down => {
                press.down(over);
                None
            }
            Pointer::Up => press.up(over),
            _ => return false,
        };
        pill.press.set(press);
        self.show_pill_buttons();
        match clicked {
            Some(Part::Fold) => self.toggle_trail(),
            Some(Part::Replay) => {
                if self.replay_showing() {
                    self.close_replay();
                } else {
                    self.open_replay();
                }
            }
            Some(Part::Action) => self.pill_click(),
            Some(Part::Keep) => self.pill_keep_click(),
            _ => {}
        }
        true
    }

    /// Paints each button's hover, press and on state.
    fn show_pill_buttons(&self) {
        let pill = &self.ui.pill;
        let press = pill.press.get();
        pill.replay.set_on(self.replay_showing());
        pill.fold.show(press, Part::Fold);
        pill.unfold.show(press, Part::Fold);
        pill.replay.show(press, Part::Replay);
        pill.action.show(press, Part::Action);
        pill.action_icon.show(press, Part::Action);
        pill.keep.show(press, Part::Keep);
        pill.keep_icon.show(press, Part::Keep);
    }

    /// Keeps the tab, so the agent cannot take it back, or unlocks a kept tab.
    fn pill_keep_click(&mut self) {
        let Some((tab, next)) = self
            .browser
            .active_tab()
            .and_then(|t| Some((t.id, t.agent.as_ref()?.pill_keep()?)))
        else {
            return;
        };
        self.human_sets_control(tab, next);
    }

    /// Takes over from a working agent, or hands the tab back to the agent.
    fn pill_click(&mut self) {
        // A done tab has no one to hand back to, so its panel has no action.
        let Some((tab, next)) = self
            .browser
            .active_tab()
            .and_then(|t| Some((t.id, t.agent.as_ref()?.pill_next()?)))
        else {
            return;
        };
        self.human_sets_control(tab, next);
    }

    /// The human gives `tab` to `next`, from the panel or the tab menu. The chrome
    /// shows it at once and the broker hears of it.
    pub(super) fn human_sets_control(&mut self, tab: TabId, next: Control) {
        tracing::info!(%tab, ?next, "human changed agent control");
        if self.browser.set_control(tab, next.clone()).is_ok() {
            self.content.control_changed(tab, &next);
            self.render(FADE_DURATION);
        }
    }

    /// Shows the panel and the page outline while the active tab belongs to an agent.
    pub(super) fn sync_pill(&self, _chrome: &ChromeLayout) {
        let pill = &self.ui.pill;
        let agent = self.browser.active_tab().and_then(|t| t.agent.as_ref());
        let (Some(agent), Some((frame, dock))) = (agent, pill.docked.get()) else {
            pill.host.setHidden(true);
            self.ui.card.set_outline(None);
            breathe(&pill.dot, false);
            return;
        };
        // The state's color: the accent while the agent works, needs-you while it waits.
        let (status, action, icon, tone) = match &agent.control {
            // The agent left. The tab is yours, with nothing to hand back.
            _ if agent.done => ("Done".to_owned(), "", "", None),
            Control::Agent => (
                "Working in this tab".to_owned(),
                "Take over",
                "hand.raised.fill",
                Some(Color::Accent),
            ),
            Control::AwaitingHuman { reason } if reason.trim().is_empty() => (
                "Needs you".to_owned(),
                "Hand back",
                "arrow.uturn.backward",
                Some(Color::NeedsYou),
            ),
            Control::AwaitingHuman { reason } => (
                format!("Needs you: {reason}"),
                "Hand back",
                "arrow.uturn.backward",
                Some(Color::NeedsYou),
            ),
            // The card over the page asks. The panel says what for, and offers to take over.
            Control::AwaitingApproval { ask } => (
                ask.status(),
                "Take over",
                "hand.raised.fill",
                Some(Color::NeedsYou),
            ),
            Control::Human => (
                "You have control".to_owned(),
                "Hand back",
                "arrow.uturn.backward",
                None,
            ),
            Control::Kept => (
                "Kept by you".to_owned(),
                "Hand back",
                "arrow.uturn.backward",
                None,
            ),
        };
        set_text(&pill.name, &title_for(&agent.name));
        set_text(&pill.status, &status);
        let shift = self.task_shift();
        pill.status
            .setTextColor(Some(&color(tone.unwrap_or(Color::Ink3))));
        pill.action.set_word(action);
        pill.action.set_icon(icon);
        pill.action_icon.set_word(action);
        pill.action_icon.set_icon(icon);
        let kept = agent.control == Control::Kept && !agent.done;
        let (keep_word, keep_glyph) = if kept {
            ("Unlock", "lock.open.fill")
        } else {
            ("Keep control", "lock.fill")
        };
        for button in [&pill.keep, &pill.keep_icon] {
            button.set_word(keep_word);
            button.set_icon(keep_glyph);
        }
        describe_buttons(pill, action, keep_word, &agent.name);
        self.ui.card.set_outline(tone.map(|color| Outline {
            color,
            width: SHEET_OUTLINE,
        }));
        if let Some(tone) = tone {
            pill.dot.set_fill(Fill::Status(tone));
        }
        pill.dot.setHidden(tone.is_none());
        breathe(&pill.dot, matches!(agent.control, Control::Agent));
        let can_replay = self.can_replay();
        pill.replay.body.setHidden(!can_replay);
        let steps = agent.trail.step_count();
        set_text(
            &pill.count,
            &if steps == 0 {
                String::new()
            } else {
                steps.to_string()
            },
        );

        pill.host.setFrame(ns_rect(frame));
        let (w, h) = (frame.width, frame.height);
        pill.body.setFrame(ns_rect(Rect::new(0.0, 0.0, w, h)));
        let open = dock == Dock::Open;
        for view in [&pill.name, &pill.status, &pill.steps, &pill.count] {
            view.setHidden(!open);
        }
        pill.task.setHidden(!open || agent.task.is_none());
        let acts = !agent.done;
        pill.action.body.setHidden(!open || !acts);
        pill.rule.setHidden(!open);
        pill.action_icon.body.setHidden(open || !acts);
        pill.keep.body.setHidden(!open || !acts);
        pill.keep_icon.body.setHidden(open || !acts);
        pill.lock.setHidden(!open || !kept);
        // The fold's icon shows the panel's own edge, so it mirrors with the panel.
        let on_right = PanelSide::across_from(self.sidebar.side()) == PanelSide::Right;
        pill.fold.set_icon(if on_right {
            "sidebar.right"
        } else {
            "sidebar.left"
        });
        pill.fold
            .set_word(&tool_tip("Fold panel", Command::ToggleAgentPanel));
        // The rail's open button points the way the panel opens: toward the page.
        pill.unfold.set_icon(if on_right {
            "chevron.left"
        } else {
            "chevron.right"
        });
        pill.unfold
            .set_word(&tool_tip("Open panel", Command::ToggleAgentPanel));
        pill.fold.body.setHidden(!open);
        pill.unfold.body.setHidden(open);
        // The fold sits on the panel's outer edge, where the rail centres it.
        let fold_left = |width: f64| fold_x(width, BUTTON, RAIL, on_right);
        let mut spots = Vec::new();
        let mark = mark_for(&agent.name);
        let (fold, action, keep, replay) = if open {
            // The mark, then the name in the serif, then the status line under
            // it. The fold takes the outer corner, so on the left it comes first.
            let fold = Rect::new(fold_left(w), PAD, BUTTON, BUTTON);
            let mark_x = if on_right {
                PAD
            } else {
                fold.max_x() + space::S8
            };
            pill.mark.show(self.mtm, mark, mark_x, PAD, MARK);
            let text_x = mark_x + MARK + space::S12;
            let name_end = if on_right {
                fold.x - space::S8
            } else {
                w - PAD
            };
            place_at(&pill.name, text_x, PAD - 2.0, name_end - text_x, 30.0);
            let status_y = PAD + 28.0;
            pill.dot.setFrame(ns_rect(Rect::new(
                text_x,
                status_y + ((18.0 - STATUS_DOT) / 2.0).round(),
                STATUS_DOT,
                STATUS_DOT,
            )));
            // A kept tab shows a lock where a dot would be.
            pill.lock.setFrame(ns_rect(Rect::new(
                text_x,
                status_y + ((18.0 - LOCK) / 2.0).round(),
                LOCK,
                LOCK,
            )));
            let status_x = if tone.is_some() {
                text_x + STATUS_DOT + space::S8
            } else if kept {
                text_x + LOCK + space::S4
            } else {
                text_x
            };
            place_at(&pill.status, status_x, status_y, w - status_x - PAD, 18.0);
            // The task, in the agent's own words, wrapped across the panel under
            // the header, all of it.
            let task_y = status_y + 18.0 + space::S8;
            let task_h = (shift - space::S8).max(0.0);
            pill.task
                .setFrame(ns_rect(Rect::new(PAD, task_y, TASK_WIDTH, task_h)));
            // The action and Keep share the row, half each.
            let across = w - PAD * 2.0;
            let half = ((across - space::S8) / 2.0).floor();
            let action = Rect::new(PAD, ACTION_TOP + shift, half, ACTION);
            let keep = Rect::new(
                action.max_x() + space::S8,
                action.y,
                across - half - space::S8,
                ACTION,
            );
            let rule_y = action.max_y() + space::S16;
            pill.rule
                .setFrame(ns_rect(Rect::new(0.0, rule_y, w, HAIRLINE)));
            let row = Rect::new(
                PAD,
                rule_y + HAIRLINE,
                w - PAD * 2.0,
                STEPS_TOP + shift - rule_y - HAIRLINE,
            );
            let steps_w = text_width(&pill.steps);
            place_at(&pill.steps, row.x, row.y, steps_w, row.height);
            place_at(
                &pill.count,
                row.x + steps_w + space::S8,
                row.y,
                text_width(&pill.count),
                row.height,
            );
            let replay_w = pill.replay.width();
            let replay = Rect::new(
                row.max_x() - replay_w + space::S8,
                row.y + ((row.height - BUTTON) / 2.0).round(),
                replay_w,
                BUTTON,
            );
            pill.action.place_box(action);
            pill.keep.place_box(keep);
            (fold, action, keep, replay)
        } else {
            // The rail: the open button first, where the open panel's fold
            // was, then the mark, the dot, the action and replay.
            let x = fold_left(w);
            let fold = Rect::new(x, PAD, BUTTON, BUTTON);
            let rail_mark = MARK - space::S4;
            let mark_x = ((w - rail_mark) / 2.0).round();
            let mark_y = fold.max_y() + space::S12;
            pill.mark.show(self.mtm, mark, mark_x, mark_y, rail_mark);
            let dot_y = mark_y + rail_mark + space::S12;
            pill.dot.setFrame(ns_rect(Rect::new(
                ((w - STATUS_DOT) / 2.0).round(),
                dot_y,
                STATUS_DOT,
                STATUS_DOT,
            )));
            let action = Rect::new(x, dot_y + STATUS_DOT + space::S16, BUTTON, BUTTON);
            let keep = Rect::new(x, action.max_y() + space::S12, BUTTON, BUTTON);
            // A done tab has no action, so replay takes its place.
            let replay = if acts {
                Rect::new(x, keep.max_y() + space::S12, BUTTON, BUTTON)
            } else {
                action
            };
            pill.action_icon.place_box(action);
            pill.keep_icon.place_box(keep);
            (fold, action, keep, replay)
        };
        pill.fold.place_box(fold);
        pill.unfold.place_box(fold);
        pill.replay.place_box(replay);
        spots.push((Part::Fold, fold));
        if acts {
            spots.push((Part::Action, action));
            spots.push((Part::Keep, keep));
        }
        if can_replay {
            spots.push((Part::Replay, replay));
        }
        if !open {
            // Anywhere else on the rail opens it, and lights the open button.
            spots = rail_spots(spots, Rect::new(0.0, 0.0, w, h));
        }
        *pill.spots.borrow_mut() = spots;
        self.show_pill_buttons();
        pill.host.setHidden(false);
    }
}

/// Puts a label at `x`, centred in a row `row` high starting at `top`.
fn place_at(label: &NSTextField, x: f64, top: f64, width: f64, row: f64) {
    place_label(label, x, width, row);
    let y = label.frame().origin.y + top;
    label.setFrameOrigin(NSPoint::new(x, y));
}

/// The agent panel. Hidden until an agent's tab shows.
pub(super) fn build_pill(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> PillViews {
    let host = EventView::new(mtm, Source::Pill, true, false);
    host.set_handler(handler(controller));
    host.track_pointer();
    host.setHidden(true);
    dark(&host);
    // Ink in both appearances, a sheet on the desk beside the page.
    let body = Surface::new(mtm, Fill::Paper, radius::SHEET);
    body.set_shadow(true);
    host.addSubview(&body);
    let dot = Surface::new(mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
    body.addSubview(&dot);
    let medium = |style: TypeStyle| TypeStyle {
        weight: Weight::Medium,
        ..style
    };
    let mark = MarkView::new(mtm, &body, true);
    // The agent's name, in the serif: the one warm, personal line in the panel.
    let name = label(mtm, "", text::NAME, Face::Display, Color::Ink);
    body.addSubview(&name);
    let status = label(mtm, "", text::SMALL, Face::Ui, Color::Accent);
    body.addSubview(&status);
    // The agent's words, so mono, the agent's voice. It wraps, never cut short.
    let task = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
    task.setFont(Some(&font(mtm, text::SMALL, Face::Mono)));
    task.setTextColor(Some(&color(Color::Ink2)));
    task.setSelectable(false);
    task.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByWordWrapping);
    body.addSubview(&task);
    let fold = Button::new(mtm, &body, Kind::Icon, Some("sidebar.right"), "Fold panel");
    let unfold = Button::new(
        mtm,
        &body,
        Kind::WashIcon,
        Some("chevron.left"),
        "Open panel",
    );
    let action = Button::new(
        mtm,
        &body,
        Kind::Primary,
        Some("hand.raised.fill"),
        "Take over",
    );
    let action_icon = Button::new(
        mtm,
        &body,
        Kind::PrimaryIcon,
        Some("hand.raised.fill"),
        "Take over",
    );
    let keep = Button::new(mtm, &body, Kind::Wash, Some("lock.fill"), "Keep control");
    let keep_icon = Button::new(
        mtm,
        &body,
        Kind::WashIcon,
        Some("lock.fill"),
        "Keep control",
    );
    let lock = symbol_view(mtm, "lock.fill", LOCK, Weight::Medium, Color::Ink3);
    lock.setHidden(true);
    body.addSubview(&lock);
    let rule = Surface::new(mtm, Fill::Separator, 0.0);
    rule.set_passive(true);
    body.addSubview(&rule);
    let steps = label(mtm, "Steps", medium(text::SMALL), Face::Ui, Color::Ink2);
    body.addSubview(&steps);
    let count = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
    body.addSubview(&count);
    let replay = Button::new(mtm, &body, Kind::Ghost, Some("play.fill"), "Replay");
    root.addSubview(&host);
    PillViews {
        host,
        body,
        dot,
        mark,
        name,
        status,
        task,
        fold,
        unfold,
        action,
        action_icon,
        keep,
        keep_icon,
        lock,
        replay,
        steps,
        count,
        rule,
        spots: RefCell::new(Vec::new()),
        press: Cell::new(Press::default()),
        docked: Cell::new(None),
    }
}

/// Draws `view` and all inside it in Ink, whatever the window's appearance.
pub(super) fn dark(view: &NSView) {
    use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua};
    // SAFETY: reading an immutable framework constant.
    let name = unsafe { NSAppearanceNameDarkAqua };
    view.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
}
