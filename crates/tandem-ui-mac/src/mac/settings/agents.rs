//! The agents section: how much agent work the sidebar shows, whether agent tabs
//! keep a replay (ADR 0034), and whether tandem keeps what agents did (ADR 0050).

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSSwitch, NSView};
use tandem_settings::AgentActivity;

use super::form::{Form, INNER_WIDTH, set_on, switch};
use super::preview::{Look, Picker};
use super::{Cx, Section};
use crate::mac::views::Fill;
use crate::tokens::Color;

/// Under the replay switch.
const REPLAY_HINT: &str = "A picture after each step, on this Mac until the tab closes.";
/// Under the agent history switch.
const HISTORY_HINT: &str = "For the agents page, on this Mac for 30 days. \
     Typed passwords and codes are never kept.";

pub(super) struct AgentsSection {
    cx: Rc<Cx>,
    form: Form,
    activity: Picker<AgentActivity>,
    replay: Retained<NSSwitch>,
    history: Retained<NSSwitch>,
}

/// Both show one agent at work and one that needs you. Only the first lets the
/// working one show.
fn activity_look(activity: AgentActivity) -> Look {
    let live = activity == AgentActivity::Everything;
    Look {
        agent: Some(if live {
            Fill::Status(Color::Accent)
        } else {
            Fill::Dot { active: false }
        }),
        ring: live,
        needs_you: true,
        ..Look::PLAIN
    }
}

impl AgentsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let form = Form::new(cx.mtm);
        let prefs = Rc::clone(&cx.prefs);
        let activity = Picker::new(cx, INNER_WIDTH, activity_look, move |v| {
            prefs.update(|s| s.appearance.agent_activity = v);
        });
        let row = form.row(cx, "Agent activity in the sidebar");
        row.below(activity.view());

        let prefs = Rc::clone(&cx.prefs);
        let replay = switch(cx, move |on| prefs.update(|s| s.replay.frames = on));
        let prefs = Rc::clone(&cx.prefs);
        let history = switch(cx, move |on| prefs.update(|s| s.agents.keep_history = on));
        form.caption(cx, "What tandem keeps");
        let row = form.row(cx, "Keep a replay of agent tabs");
        row.set_hint(REPLAY_HINT);
        row.control(&replay);
        let row = form.row(cx, "Keep agent history");
        row.set_hint(HISTORY_HINT);
        row.control(&history);
        form.note(
            cx,
            "Neither is ever sent anywhere. Turning history off forgets it.",
        );

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            form,
            activity,
            replay,
            history,
        });
        this.refresh();
        this
    }
}

impl Section for AgentsSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let s = self.cx.prefs.get();
        self.activity.select(s.appearance.agent_activity);
        set_on(&self.replay, s.replay.frames);
        set_on(&self.history, s.agents.keep_history);
        self.form.layout();
    }
}
