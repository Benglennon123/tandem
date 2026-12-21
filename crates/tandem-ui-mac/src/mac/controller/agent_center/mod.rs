//! The agents page: every agent, the tabs each holds, and what each did, on the
//! page sheet where a web page would be.
//!
//! The model is `model::agent_center`. The shell owns the one [`AgentCenter`] and
//! hands it in on each [`AgentsPage::refresh`]. The page draws it and reports what the
//! human pressed as an [`AgentsAction`]. It holds no policy: pausing, stopping and
//! handing tabs over all go through the broker, and come back as news. The window
//! hosts it the way it hosts settings, through `cover`.

mod body;
mod cards;
mod chip;
mod connect;
mod list;
mod page;
mod rules;
mod timeline;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use objc2::MainThreadMarker;
use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle};
use tandem_connect::Setup;
use tandem_core::{AgentId, Control, TabId};

use super::{CoverHost, FADE_DURATION, State};
use crate::model::agent_center::{AgentCenter, Pick, SiteRule};

/// What the human pressed on the agents page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentsAction {
    /// Show an agent or an earlier task.
    Pick(Pick),
    /// Pause the agent in every tab.
    Pause(AgentId),
    /// Let a paused agent carry on.
    Resume(AgentId),
    /// Stop the agent, once the human confirmed.
    Stop(AgentId),
    /// Show the tab in its window.
    GoTo(TabId),
    /// Take the tab from its agent.
    TakeOver(TabId),
    /// Hand the tab back to its agent.
    HandBack(TabId),
}

/// A tab's title, host and icon, as its window shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabLabel {
    /// The page title.
    pub title: String,
    /// The host, such as `github.com`.
    pub host: String,
    /// The site's icon, as PNG bytes, once it has one.
    pub favicon: Option<Arc<[u8]>>,
    /// The letter that stands in for the icon.
    pub badge: char,
}

/// What a refresh reads besides the model: each tab's label, while its tab is open,
/// and the site rules for the agent showing.
pub struct AgentsView<'a> {
    /// Every agent and what each did.
    pub center: &'a AgentCenter,
    /// A tab's label, or `None` once it closed.
    pub tab: &'a dyn Fn(TabId) -> Option<TabLabel>,
    /// What per-site rules say for the agent showing. Empty until they exist.
    pub rules: &'a [SiteRule],
}

/// The agents page. Build it once and keep it. It shows in one window at a time.
pub struct AgentsPage {
    mtm: MainThreadMarker,
    /// The profile folder, where the site rules live.
    profile: PathBuf,
    /// Where agent apps are and what connects them.
    setup: Setup,
    on_action: Rc<dyn Fn(AgentsAction)>,
    page: RefCell<Option<Rc<page::Page>>>,
}

impl AgentsPage {
    /// Shows nothing yet. Site rules are read from `profile`, and `setup` says
    /// how to connect agent apps. `on_action` runs for
    /// each press.
    #[must_use]
    pub fn new(
        mtm: MainThreadMarker,
        profile: PathBuf,
        setup: Setup,
        on_action: impl Fn(AgentsAction) + 'static,
    ) -> Self {
        Self {
            mtm,
            profile,
            setup,
            on_action: Rc::new(on_action),
            page: RefCell::new(None),
        }
    }

    /// Shows the page on the sheet of the window `host` reaches, leaving any other
    /// window it showed in.
    pub fn show(&self, host: CoverHost, view: &AgentsView<'_>) {
        if let Some(old) = self.page.borrow_mut().take() {
            old.close();
        }
        let page = page::Page::new(
            self.mtm,
            host,
            &self.profile,
            self.setup.clone(),
            Rc::clone(&self.on_action),
        );
        page.show(view);
        *self.page.borrow_mut() = Some(page);
        tracing::info!("agents page shown");
    }

    /// True while the page shows in some window.
    #[must_use]
    pub fn showing(&self) -> bool {
        self.page.borrow().as_ref().is_some_and(|p| p.showing())
    }

    /// Draws the model again, if the page shows.
    pub fn refresh(&self, view: &AgentsView<'_>) {
        let page = self.page.borrow().clone();
        match page {
            Some(page) if page.showing() => page.render(view),
            Some(_) => *self.page.borrow_mut() = None,
            None => {}
        }
    }
}

/// When a task began, as "Today, 2:04 PM" in the human's own locale.
fn when(at: SystemTime) -> String {
    format(at, NSDateFormatterStyle::MediumStyle)
}

/// The time of day alone, as "2:04 PM" in the human's own locale.
fn clock(at: SystemTime) -> String {
    format(at, NSDateFormatterStyle::NoStyle)
}

fn format(at: SystemTime, date_style: NSDateFormatterStyle) -> String {
    let secs = at
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(date_style);
    formatter.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    formatter.setDoesRelativeDateFormatting(true);
    let date = NSDate::dateWithTimeIntervalSince1970(secs);
    formatter.stringFromDate(&date).to_string()
}

impl State {
    /// Shows `tab`, in whichever space holds it. False if this window lacks it.
    pub(crate) fn show_agent_tab(&mut self, tab: TabId) -> bool {
        if self.browser.activate(tab).is_err() {
            return false;
        }
        self.render(FADE_DURATION);
        true
    }

    /// Takes `tab` from its agent, or hands it back, as the agent panel's action
    /// does. Does nothing unless that is the panel's action now.
    pub(crate) fn set_agent_tab_control(&mut self, tab: TabId, to: Control) {
        let next = self
            .browser
            .tab(tab)
            .and_then(|t| t.agent.as_ref()?.pill_next());
        if next.as_ref() != Some(&to) {
            return;
        }
        tracing::info!(%tab, ?to, "human changed agent control from the agents page");
        if self.browser.set_control(tab, to.clone()).is_ok() {
            self.content.control_changed(tab, &to);
            self.render(FADE_DURATION);
        }
    }

    /// The title and host of `tab`, if this window holds it.
    pub(crate) fn agent_tab_label(&self, tab: TabId) -> Option<TabLabel> {
        let t = self.browser.tab(tab)?;
        Some(TabLabel {
            title: t.title.clone(),
            host: t.host(),
            favicon: t.favicon.clone(),
            badge: t.badge(),
        })
    }
}
