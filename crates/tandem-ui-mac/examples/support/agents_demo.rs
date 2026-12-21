//! The agents page with two agents at work and one earlier task: `--demo agents`.
//! The model is fed as the shell feeds it, from broker news, steps and control
//! changes, on the demo window's two agent tabs.

use std::time::{Duration, SystemTime};

use crate::connect_demo;
use tandem_core::agents::{AgentEvent, AgentNews};
use tandem_core::trail::{Step, Target};
use tandem_core::{AgentId, Control, TabId};
use tandem_history::{AgentLine, AgentTask};
use tandem_ui_mac::mac::{AgentsPage, AgentsView, BrowserChrome, TabLabel};
use tandem_ui_mac::model::Section;
use tandem_ui_mac::model::agent_center::{AgentCenter, Pick};

/// Shows the page over `chrome`. Keep what it returns while the page shows.
pub(crate) fn show(
    mtm: objc2::MainThreadMarker,
    chrome: &BrowserChrome,
) -> anyhow::Result<AgentsPage> {
    // Site rules go to a scratch profile, never the human's.
    let profile = std::env::temp_dir().join("tandem-agents-demo");
    show_in(mtm, chrome, profile, None)
}

/// The page on Connect an agent, on a scratch Mac: `--demo connect`. Keep both while the
/// page shows.
pub(crate) fn connect(
    mtm: objc2::MainThreadMarker,
    chrome: &BrowserChrome,
) -> anyhow::Result<(AgentsPage, tempfile::TempDir)> {
    let dir = tempfile::tempdir()?;
    let setup = connect_demo::setup(dir.path())?;
    let page = AgentsPage::new(mtm, dir.path().to_owned(), setup, |_| {});
    let view = AgentsView {
        center: &AgentCenter::default(),
        tab: &|_| None,
        rules: &[],
    };
    page.show(chrome.cover_host(), &view);
    Ok((page, dir))
}

/// The page on its Site rules, with two sample rules: `--demo site-rules`. Keep
/// both while the page shows.
pub(crate) fn site_rules(
    mtm: objc2::MainThreadMarker,
    chrome: &BrowserChrome,
) -> anyhow::Result<(AgentsPage, tempfile::TempDir)> {
    use tandem_core::RuleAuthor;
    use tandem_site_rules::{SitePattern, SiteRuleStore};

    let profile = tempfile::tempdir()?;
    let rules = SiteRuleStore::open(profile.path())?;
    let site = SitePattern::parse("example.org")?;
    rules.add(&site, "Read pages only", RuleAuthor::Human)?;
    rules.add(
        &site,
        "Export is in the Download menu",
        RuleAuthor::Agent("claude".into()),
    )?;
    let page = show_in(mtm, chrome, profile.path().to_owned(), Some(Pick::Rules))?;
    Ok((page, profile))
}

fn show_in(
    mtm: objc2::MainThreadMarker,
    chrome: &BrowserChrome,
    profile: std::path::PathBuf,
    pick: Option<Pick>,
) -> anyhow::Result<AgentsPage> {
    use anyhow::Context as _;
    let browser = chrome.browser().context("the chrome has no browser")?;
    let tabs = browser.active_space().section(Section::Agents).to_vec();
    let (shop, login) = match tabs.as_slice() {
        [a, b, ..] => (*a, *b),
        _ => anyhow::bail!("the demo has no agent tabs"),
    };
    let mut center = center(shop, login);
    if let Some(pick) = pick {
        center.choose(pick);
    }
    let setup = connect_demo::setup(&profile)?;
    let page = AgentsPage::new(mtm, profile, setup, |action| {
        tracing::info!(?action, "pressed");
    });
    let label = move |tab: TabId| {
        let t = browser.tab(tab)?;
        Some(TabLabel {
            title: t.title.clone(),
            host: t.host(),
            favicon: t.favicon.clone(),
            badge: t.badge(),
        })
    };
    let view = AgentsView {
        center: &center,
        tab: &label,
        rules: &[],
    };
    page.show(chrome.cover_host(), &view);
    Ok(page)
}

fn center(shop: TabId, login: TabId) -> AgentCenter {
    let start = SystemTime::now() - Duration::from_secs(40 * 60);
    let at = |mins: u64| start + Duration::from_secs(mins * 60);
    let mut c = AgentCenter::default();
    let claude = AgentId::new();
    let codex = AgentId::new();
    let news = |c: &mut AgentCenter, agent, event, mins| {
        c.news(AgentNews { agent, event }, at(mins));
    };
    news(
        &mut c,
        claude,
        AgentEvent::Connected {
            name: "claude".into(),
        },
        0,
    );
    news(
        &mut c,
        claude,
        AgentEvent::Holds {
            tab: shop,
            taken: false,
        },
        1,
    );
    news(
        &mut c,
        claude,
        AgentEvent::CallStarted {
            tool: "execute".into(),
        },
        1,
    );
    for step in [
        Step::Went {
            to: "www.amazon.com".into(),
        },
        Step::Landed {
            title: "Amazon.com".into(),
            place: "www.amazon.com".into(),
        },
        Step::Typed {
            into: Some(Target::new("searchbox", "Search Amazon")),
            text: Some("tandem bicycle".into()),
            submitted: true,
        },
        Step::Landed {
            title: "Amazon.com : tandem bicycle".into(),
            place: "www.amazon.com/s".into(),
        },
        Step::Read,
    ] {
        c.step(shop, &step, at(2));
    }
    news(
        &mut c,
        claude,
        AgentEvent::CallEnded {
            ok: true,
            ms: 7_400,
        },
        3,
    );
    news(
        &mut c,
        claude,
        AgentEvent::CallStarted {
            tool: "execute".into(),
        },
        4,
    );
    c.step(
        shop,
        &Step::Clicked {
            target: Some(Target::new("link", "Schwinn Twinn Classic")),
        },
        at(5),
    );
    news(
        &mut c,
        claude,
        AgentEvent::Holds {
            tab: login,
            taken: false,
        },
        6,
    );
    c.step(
        login,
        &Step::Typed {
            into: Some(Target::new("textbox", "Password")),
            text: None,
            submitted: false,
        },
        at(6),
    );
    let wait = Control::AwaitingHuman {
        reason: "sign in to continue".into(),
    };
    c.control(login, &wait, at(7));

    news(
        &mut c,
        codex,
        AgentEvent::Connected {
            name: "codex".into(),
        },
        10,
    );
    news(&mut c, codex, AgentEvent::Paused, 12);
    c.set_earlier(vec![AgentTask {
        key: "earlier".into(),
        agent: "claude".into(),
        started: start - Duration::from_secs(86_400),
        ended: Some(start - Duration::from_secs(86_000)),
        ending: Some("gone".into()),
    }]);
    c.set_earlier_lines(
        "earlier",
        vec![AgentLine {
            at: start,
            run: 1,
            tab: None,
            kind: "step".into(),
            text: "read the page".into(),
        }],
    );
    c.choose(Pick::Agent(claude));
    c
}
