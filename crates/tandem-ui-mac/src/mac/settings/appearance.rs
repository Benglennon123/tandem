//! The appearance section: theme, sidebar side and agent accent. How much agent
//! work shows is in the Agents pane. The options follow the Customization table
//! in `docs/brand.md`.
//!
//! Each is picked from tiles that show the window with that option applied, not
//! from a menu of names. Every change applies at once.

use std::rc::Rc;

use objc2_app_kit::NSView;
use tandem_settings::{AgentAccent, AppearanceSettings, SidebarSide, Theme};

use super::form::{Form, INNER_WIDTH};
use super::preview::{Look, Picker};
use super::{Cx, Section};
use crate::mac::views::Fill;
use crate::model::appearance::accent_token;

/// Under the agent accent tiles.
const ACCENT_HINT: &str = "Marks agent activity and nothing else.";

pub(super) struct AppearanceSection {
    cx: Rc<Cx>,
    form: Form,
    theme: Picker<Theme>,
    side: Picker<SidebarSide>,
    accent: Picker<AgentAccent>,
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

fn accent_look(accent: AgentAccent) -> Look {
    Look {
        agent: Some(Fill::Swatch(accent_token(accent))),
        ring: true,
        ..Look::PLAIN
    }
}

impl AppearanceSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let form = Form::new(cx.mtm);
        let theme = Picker::new(cx, INNER_WIDTH, theme_look, set(cx, |a, v| a.theme = v));
        let side = Picker::new(
            cx,
            INNER_WIDTH,
            side_look,
            set(cx, |a, v| a.sidebar_side = v),
        );
        let accent = Picker::new(cx, INNER_WIDTH, accent_look, set(cx, |a, v| a.accent = v));
        form.row(cx, "Theme").below(theme.view());
        form.card();
        form.row(cx, "Sidebar").below(side.view());
        form.card();
        let row = form.row(cx, "Agent accent");
        row.set_hint(ACCENT_HINT);
        row.below(accent.view());

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            form,
            theme,
            side,
            accent,
        });
        this.refresh();
        this
    }
}

impl Section for AppearanceSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let a = self.cx.prefs.get().appearance;
        self.theme.select(a.theme);
        self.side.select(a.sidebar_side);
        self.accent.select(a.accent);
        self.form.layout();
    }
}
