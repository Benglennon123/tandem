//! The appearance section: theme, sidebar side, Essentials grid, agent accent
//! and agent activity. The options follow the Customization table in `docs/brand.md`.
//!
//! Each is picked from tiles that show the window with that option applied, not
//! from a menu of names. Every change applies at once.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use tandem_settings::{
    AgentAccent, AgentActivity, AppearanceSettings, EssentialsShape, SidebarSide, Theme,
};

use super::preview::{Look, Picker};
use super::rows::hint;
use super::{BODY_WIDTH, Cx, Flipped, Section};
use crate::mac::style::ns_rect;
use crate::mac::views::Fill;
use crate::model::appearance::accent_token;
use crate::model::layout::Rect;
use crate::tokens::{Color, space, text};

/// Under the Essentials grid tiles.
const ESSENTIALS_HINT: &str = "The grid holds one full shape and no more.";

/// Under the agent accent tiles.
const ACCENT_HINT: &str = "Marks agent activity and nothing else.";

pub(super) struct AppearanceSection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    theme: Picker<Theme>,
    side: Picker<SidebarSide>,
    essentials: Picker<EssentialsShape>,
    accent: Picker<AgentAccent>,
    activity: Picker<AgentActivity>,
}

/// A closure that changes one appearance setting and saves it.
fn set<T: 'static>(
    cx: &Cx,
    f: impl Fn(&mut AppearanceSettings, T) + 'static,
) -> impl Fn(T) + 'static {
    let prefs = Rc::clone(&cx.prefs);
    move |value| prefs.update(|s| f(&mut s.appearance, value))
}

fn theme_look(theme: Theme) -> Look {
    match theme {
        Theme::MatchSystem => Look {
            halves: true,
            ..Look::PLAIN
        },
        other => Look {
            dark: other.dark(),
            ..Look::PLAIN
        },
    }
}

fn side_look(side: SidebarSide) -> Look {
    Look {
        side,
        ..Look::PLAIN
    }
}

fn essentials_look(shape: EssentialsShape) -> Look {
    Look {
        grid: Some(shape),
        ..Look::PLAIN
    }
}

fn accent_look(accent: AgentAccent) -> Look {
    Look {
        agent: Some(Fill::Swatch(accent_token(accent))),
        ring: true,
        ..Look::PLAIN
    }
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

/// Stacks a name and its picker at `y`. Returns the height used.
fn group(cx: &Cx, view: &Flipped, title: &str, picker: &Flipped, y: f64) -> f64 {
    let name = cx.label(title, text::BODY, Color::Ink);
    name.setFrame(ns_rect(Rect::new(0.0, y, BODY_WIDTH, text::BODY.line)));
    view.addSubview(&name);
    let top = y + text::BODY.line + space::S8;
    let height = picker.frame().size.height;
    picker.setFrame(ns_rect(Rect::new(0.0, top, BODY_WIDTH, height)));
    view.addSubview(picker);
    top + height - y
}

impl AppearanceSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let view = Flipped::new(cx.mtm);
        let theme = Picker::new(cx, BODY_WIDTH, theme_look, set(cx, |a, v| a.theme = v));
        let side = Picker::new(
            cx,
            BODY_WIDTH,
            side_look,
            set(cx, |a, v| a.sidebar_side = v),
        );
        let essentials = Picker::new(
            cx,
            BODY_WIDTH,
            essentials_look,
            set(cx, |a, v| a.essentials = v),
        );
        let accent = Picker::new(cx, BODY_WIDTH, accent_look, set(cx, |a, v| a.accent = v));
        let activity = Picker::new(
            cx,
            BODY_WIDTH,
            activity_look,
            set(cx, |a, v| a.agent_activity = v),
        );

        let mut y = 0.0;
        y += group(cx, &view, "Theme", theme.view(), y) + space::S32;
        y += group(cx, &view, "Sidebar", side.view(), y) + space::S32;
        y += group(cx, &view, "Essentials", essentials.view(), y) + space::S12;
        y += hint(cx, &view, ESSENTIALS_HINT, y + space::S4) + space::S32;
        y += group(cx, &view, "Agent accent", accent.view(), y) + space::S12;
        y += hint(cx, &view, ACCENT_HINT, y + space::S4) + space::S32;
        y += group(cx, &view, "Agent activity", activity.view(), y);
        view.set_height(y);

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            view,
            theme,
            side,
            essentials,
            accent,
            activity,
        });
        this.refresh();
        this
    }
}

impl Section for AppearanceSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let a = self.cx.prefs.get().appearance;
        self.theme.select(a.theme);
        self.side.select(a.sidebar_side);
        self.essentials.select(a.essentials);
        self.accent.select(a.accent);
        self.activity.select(a.agent_activity);
    }
}
