//! The appearance section: theme, agent accent, density, sidebar side, paper
//! grain and agent activity. The options follow the Customization table in
//! `docs/brand.md`. Every change applies at once.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSPopUpButton, NSView};
use tandem_settings::{
    AgentAccent, AgentActivity, AppearanceSettings, Density, SidebarSide, Theme,
};

use super::rows::{ROW_STEP, checkbox, hint, menu, select, set_checked};
use super::{Cx, Flipped, Section};
use crate::tokens::space;

/// Under the agent accent menu.
const ACCENT_HINT: &str = "Marks agent activity and nothing else.";

pub(super) struct AppearanceSection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    theme: Retained<NSPopUpButton>,
    accent: Retained<NSPopUpButton>,
    density: Retained<NSPopUpButton>,
    side: Retained<NSPopUpButton>,
    activity: Retained<NSPopUpButton>,
    grain: Retained<NSButton>,
}

/// A closure that changes one appearance setting and saves it.
fn set<T: 'static>(
    cx: &Cx,
    f: impl Fn(&mut AppearanceSettings, T) + 'static,
) -> impl Fn(T) + 'static {
    let prefs = Rc::clone(&cx.prefs);
    move |value| prefs.update(|s| f(&mut s.appearance, value))
}

impl AppearanceSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let view = Flipped::new(cx.mtm);
        let mut y = 0.0;
        let theme = menu::<Theme>(cx, &view, "Theme", y, set(cx, |a, v| a.theme = v));
        y += ROW_STEP;
        let accent =
            menu::<AgentAccent>(cx, &view, "Agent accent", y, set(cx, |a, v| a.accent = v));
        y += ROW_STEP;
        y += hint(cx, &view, ACCENT_HINT, y) + space::S12;
        let density = menu::<Density>(cx, &view, "Density", y, set(cx, |a, v| a.density = v));
        y += ROW_STEP;
        let side = menu::<SidebarSide>(
            cx,
            &view,
            "Sidebar side",
            y,
            set(cx, |a, v| a.sidebar_side = v),
        );
        y += ROW_STEP;
        let activity = menu::<AgentActivity>(
            cx,
            &view,
            "Agent activity",
            y,
            set(cx, |a, v| a.agent_activity = v),
        );
        y += ROW_STEP + space::S4;
        let grain = checkbox(
            cx,
            &view,
            "Paper grain on the sidebar",
            y,
            set(cx, |a, v| a.paper_grain = v),
        );
        y += ROW_STEP;
        view.set_height(y - space::S8);

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            view,
            theme,
            accent,
            density,
            side,
            activity,
            grain,
        });
        this.refresh();
        this
    }
}

impl Section for AppearanceSection {
    fn title(&self) -> &'static str {
        "Appearance"
    }

    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let a = self.cx.prefs.get().appearance;
        select(&self.theme, a.theme);
        select(&self.accent, a.accent);
        select(&self.density, a.density);
        select(&self.side, a.sidebar_side);
        select(&self.activity, a.agent_activity);
        set_checked(&self.grain, a.paper_grain);
    }
}
