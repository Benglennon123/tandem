//! The welcome's agents step: the agent apps with a Connect button on each, as the
//! agents page shows them. Moving on without pressing one changes nothing.

use std::rc::{Rc, Weak};

use objc2_app_kit::NSView;

use super::super::{BODY_WIDTH, Cx, Section};
use crate::mac::connect::ConnectPanel;

pub(super) struct AgentsSection {
    panel: Rc<ConnectPanel>,
}

impl AgentsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let page: Weak<Cx> = Rc::downgrade(cx);
        let panel = ConnectPanel::new(
            cx.mtm,
            cx.prefs.agent_setup(&cx.home),
            "welcome",
            move || {
                if let Some(cx) = page.upgrade() {
                    cx.relayout();
                }
            },
        );
        Rc::new(Self { panel })
    }

    /// True when an agent app is connected.
    pub(super) fn connected(&self) -> bool {
        self.panel.connected()
    }
}

impl Section for AgentsSection {
    fn view(&self) -> &NSView {
        self.panel.view()
    }

    fn refresh(&self) {
        self.panel.refresh(BODY_WIDTH);
    }
}
