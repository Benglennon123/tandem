//! The agent apps and a Connect button on each, as the welcome and the agents page both
//! show them, with a first task to try under them.
//!
//! What a row says is read from the app's config each time, never from what was pressed.
//! Rows and words are `model::connect`. `tandem-connect` finds the apps and edits their
//! configs, only when a button here is pressed.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSButton, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use tandem_connect::{Client, Setup, Status};
use tandem_telemetry::Event;

use super::controller::copy_to_clipboard;
use super::controller::pill::mark::MarkView;
use super::settings::{Bound, CONTROL_HEIGHT, Flipped, paragraph, place_text, push_button};
use super::style::{label, text_width};
use super::views::{Fill, Surface};
use crate::model::agent_mark::mark_for;
use crate::model::connect::{
    COPIED, COPY, ConnectRow, Found, TASK, TASK_TITLE, bridge_problem, outcome, problem, rows,
    task_lead,
};
use crate::tokens::agents_page::{LIST_MARK, LIST_ROW};
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, space, text};

/// Between a card's edge and what sits in it.
const INSET: f64 = space::S16;
/// Above and below what a row holds.
const PAD: f64 = space::S12;

/// The apps and the first task, stacked in one view.
pub(super) struct ConnectPanel {
    mtm: MainThreadMarker,
    view: Retained<Flipped>,
    setup: Setup,
    /// Where it shows, as telemetry names it.
    place: &'static str,
    width: Cell<f64>,
    /// The app the human connected last.
    last: Cell<Option<Client>>,
    /// Why the last press failed, until the next look at the configs.
    failed: RefCell<Option<(Client, String)>>,
    /// Whether any app runs this tandem, as of the last look at the configs.
    connected: Cell<bool>,
    /// The button that copies the first task, while it shows.
    copy: RefCell<Option<Retained<NSButton>>>,
    /// Runs after a press changed the height.
    on_resize: Box<dyn Fn()>,
    /// Targets of the buttons, this build's and the one before. A press rebuilds the
    /// rows from inside its own target, so that target lives one more build.
    bound: RefCell<[Vec<Bound>; 2]>,
    me: Weak<Self>,
}

impl ConnectPanel {
    /// An empty panel. [`Self::refresh`] fills it.
    pub(super) fn new(
        mtm: MainThreadMarker,
        setup: Setup,
        place: &'static str,
        on_resize: impl Fn() + 'static,
    ) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            mtm,
            view: Flipped::new(mtm),
            setup,
            place,
            width: Cell::new(0.0),
            last: Cell::new(None),
            failed: RefCell::new(None),
            connected: Cell::new(false),
            copy: RefCell::new(None),
            on_resize: Box::new(on_resize),
            bound: RefCell::new([Vec::new(), Vec::new()]),
            me: me.clone(),
        })
    }

    /// The view, its frame height the panel's height.
    pub(super) fn view(&self) -> &NSView {
        &self.view
    }

    /// Reads every app's config again and draws the rows `width` wide.
    pub(super) fn refresh(&self, width: f64) {
        self.width.set(width);
        *self.failed.borrow_mut() = None;
        self.build();
    }

    /// True when an app is connected, as of the last look at the configs.
    pub(super) fn connected(&self) -> bool {
        self.connected.get()
    }

    /// Connects `client`, as its button asks.
    fn connect(&self, client: Client) {
        let env = &self.setup.env;
        let result = self
            .setup
            .bridge
            .clone()
            .map_err(Into::into)
            .and_then(|bridge| client.connect(env, &bridge))
            .map(drop);
        tandem_telemetry::record(Event::AgentSetup {
            client: tandem_telemetry::client_kind(client.name()),
            outcome: outcome(&result),
            place: self.place,
        });
        let failed = result.err().map(|error| {
            tracing::warn!(client = client.name(), %error, "could not connect an agent app");
            (client, problem(&error, &env.home))
        });
        self.last.set(failed.is_none().then_some(client));
        *self.failed.borrow_mut() = failed;
        self.build();
        (self.on_resize)();
    }

    /// Where each app stands, from its config.
    fn found(&self) -> Vec<Found> {
        let Setup { env, bridge } = &self.setup;
        let failed = self.failed.borrow();
        Client::ALL
            .into_iter()
            .map(|client| {
                if let Some((_, why)) = failed.as_ref().filter(|(c, _)| *c == client) {
                    return (client, Err(why.clone()));
                }
                let status = client.status(env, bridge.as_ref().ok());
                (client, status.map_err(|error| problem(&error, &env.home)))
            })
            .collect()
    }

    fn build(&self) {
        for old in self.view.subviews().iter() {
            old.removeFromSuperview();
        }
        let found = self.found();
        self.connected
            .set(found.iter().any(|(_, s)| s == &Ok(Status::Connected)));
        let mut bound = Vec::new();
        let mut y = 0.0;
        if let Err(why) = self.setup.bridge {
            let note = paragraph(self.mtm, bridge_problem(why), text::BODY, Color::Danger);
            self.view.addSubview(&note);
            y += place_text(&note, 0.0, y, self.width.get()) + space::S16;
        }
        let card = self.card();
        let top = y;
        for (i, row) in rows(&found, self.setup.bridge.is_ok()).iter().enumerate() {
            if i > 0 {
                self.hairline(y);
            }
            y += self.row(row, y, &mut bound);
        }
        self.size_card(&card, top, y);
        if let Some(lead) = task_lead(&found, self.last.get()) {
            y += space::S16;
            y += self.task(&lead, y, &mut bound);
        }
        self.view.setFrameSize(NSSize::new(self.width.get(), y));
        let mut kept = self.bound.borrow_mut();
        let last = std::mem::replace(&mut kept[0], bound);
        let older = std::mem::replace(&mut kept[1], last);
        drop(kept);
        drop(older);
    }

    /// Draws one app with its top at `y`. Returns its height.
    fn row(&self, row: &ConnectRow, y: f64, bound: &mut Vec<Bound>) -> f64 {
        let mtm = self.mtm;
        let name = row.client.name();
        let words_x = INSET + LIST_MARK + space::S12;
        let mut right = self.width.get() - INSET;
        let button = row.button.map(|words| {
            let me = self.me.clone();
            let client = row.client;
            let button = self.button(words, &format!("{words}: {name}"), bound, move || {
                if let Some(this) = me.upgrade() {
                    this.connect(client);
                }
            });
            right -= button.fittingSize().width.ceil();
            button
        });
        let state = row.state.map(|words| {
            let state = label(mtm, words, text::SMALL, Face::Ui, Color::Ink2);
            right -= text_width(&state);
            self.view.addSubview(&state);
            state
        });
        let words_w = (right - space::S16 - words_x).max(0.0);

        let title = label(mtm, name, text::BODY, Face::Ui, Color::Ink);
        self.view.addSubview(&title);
        let hint = row.hint.as_ref().map(|(words, failed)| {
            let tint = if *failed { Color::Danger } else { Color::Ink2 };
            let hint = paragraph(mtm, words, text::SMALL, tint);
            self.view.addSubview(&hint);
            let height = place_text(&hint, words_x, 0.0, words_w);
            (hint, height)
        });
        let words_h = text::BODY.line + hint.as_ref().map_or(0.0, |(_, h)| h + 2.0);
        let height = (words_h + 2.0 * PAD).max(LIST_ROW);
        let middle = |h: f64| (y + (height - h) / 2.0).round();

        let words_y = middle(words_h);
        title.setFrame(rect(words_x, words_y, words_w, text::BODY.line));
        if let Some((hint, _)) = &hint {
            hint.setFrameOrigin(NSPoint::new(words_x, words_y + text::BODY.line + 2.0));
        }
        MarkView::new(mtm, &self.view, false).show(
            mtm,
            mark_for(name),
            INSET,
            middle(LIST_MARK),
            LIST_MARK,
        );
        if let Some(button) = button {
            let w = button.fittingSize().width.ceil();
            button.setFrame(rect(right, middle(CONTROL_HEIGHT), w, CONTROL_HEIGHT));
        }
        if let Some(state) = state {
            let w = text_width(&state);
            state.setFrame(rect(right, middle(text::SMALL.line), w, text::SMALL.line));
        }
        height
    }

    /// Draws the first task on a card of its own at `y`. Returns its height.
    fn task(&self, lead: &str, y: f64, bound: &mut Vec<Bound>) -> f64 {
        let mtm = self.mtm;
        let card = self.card();
        let me = self.me.clone();
        let button = self.button(COPY, "Copy the first task", bound, move || {
            if let Some(this) = me.upgrade()
                && copy_to_clipboard(TASK)
                && let Some(button) = this.copy.borrow().as_ref()
            {
                button.setTitle(&NSString::from_str(COPIED));
            }
        });
        // As wide as its longer word, so it holds still when pressed.
        button.setTitle(&NSString::from_str(COPIED));
        let w = button.fittingSize().width.ceil();
        button.setTitle(&NSString::from_str(COPY));
        let right = self.width.get() - INSET - w;
        button.setFrame(rect(right, y + PAD, w, CONTROL_HEIGHT));
        let words_w = (right - space::S16 - INSET).max(0.0);

        let medium = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let mut at = y + PAD;
        for (words, style, tint, gap) in [
            (TASK_TITLE, medium, Color::Ink, 2.0),
            (lead, text::SMALL, Color::Ink2, space::S12),
            (TASK, text::BODY, Color::Ink, 0.0),
        ] {
            let field = paragraph(mtm, words, style, tint);
            // The task can be selected and copied by hand too.
            field.setSelectable(words == TASK);
            self.view.addSubview(&field);
            at += place_text(&field, INSET, at, words_w) + gap;
        }
        at += PAD;
        self.size_card(&card, y, at);
        *self.copy.borrow_mut() = Some(button);
        at - y
    }

    /// A native button that calls `f`, which VoiceOver names `spoken`.
    fn button(
        &self,
        words: &str,
        spoken: &str,
        bound: &mut Vec<Bound>,
        f: impl Fn() + 'static,
    ) -> Retained<NSButton> {
        let (button, target) = push_button(self.mtm, words, f);
        bound.push(target);
        let spoken = NSString::from_str(spoken);
        // SAFETY: `setAccessibilityLabel:` takes a string, which it copies.
        let () = unsafe { msg_send![&*button, setAccessibilityLabel: &*spoken] };
        self.view.addSubview(&button);
        button
    }

    fn card(&self) -> Retained<Surface> {
        let card = Surface::new(self.mtm, Fill::Bar, radius::ROW);
        self.view.addSubview(&card);
        card
    }

    fn size_card(&self, card: &Surface, top: f64, bottom: f64) {
        card.setFrame(rect(0.0, top, self.width.get(), bottom - top));
    }

    fn hairline(&self, y: f64) {
        let line = Surface::new(self.mtm, Fill::Separator, 0.0);
        line.setFrame(rect(INSET, y, self.width.get() - 2.0 * INSET, HAIRLINE));
        self.view.addSubview(&line);
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
