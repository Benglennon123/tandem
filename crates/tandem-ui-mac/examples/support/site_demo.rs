//! The website hero: you review a pull request in your own tab while Claude walks an app's
//! onboarding on localhost in one of its own, then asks before it sends the invites. Four
//! moments, one per demo:
//!
//! - `--demo site-you`: you are on the pull request, Claude works in the tray.
//! - `--demo site-asks`: Claude's tab waits on you to approve sending the invites.
//! - `--demo site-card`: you opened Claude's tab, and it asks in its panel.
//! - `--demo site-working`: you allowed it, and Claude carries on in its tab.
//!
//! And one everyday window, for the browser section:
//!
//! - `--demo site-hero`: you are on tandem's repo on GitHub, with no agent at work.
//!
//! `--icons <dir>` gives each tab the icon in `<dir>/<host>.png`, so tiles and rows
//! show icons, not letters. `site/scripts/hero/make.sh` draws all five.

use std::path::Path;
use std::sync::Arc;

use tandem_core::trail::{Step, Target};
use tandem_core::{Ask, AskKind, Control};
use tandem_ui_mac::model::{Browser, Section};

/// The demo names this module draws.
pub(crate) const STEPS: [&str; 5] = [
    "site-hero",
    "site-you",
    "site-asks",
    "site-card",
    "site-working",
];

/// What Claude asks to do, in every step that asks.
fn ask() -> Ask {
    Ask {
        kind: AskKind::Commit,
        what: "click \"Send invites\"".to_owned(),
        site: "localhost:3000".to_owned(),
        payment: false,
    }
}

/// What Claude did before it asks: signed up, named a workspace and filled in the
/// invites, all but its last click.
fn steps() -> Vec<Step> {
    let app = "localhost:3000";
    let typed = |name: &str, text: &str| Step::Typed {
        into: Some(Target::new("textbox", name)),
        text: Some(text.into()),
        submitted: false,
    };
    let clicked = |name: &str| Step::Clicked {
        target: Some(Target::new("button", name)),
    };
    vec![
        Step::Went {
            to: format!("{app}/signup"),
        },
        typed("Email", "sam@example.com"),
        clicked("Create account"),
        Step::Landed {
            title: "Name your workspace".into(),
            place: format!("{app}/onboarding"),
        },
        typed("Workspace", "Acme"),
        clicked("Continue"),
        Step::Landed {
            title: "Invite your team".into(),
            place: format!("{app}/onboarding/invite"),
        },
        typed("Emails", "maya@, li@, tom@"),
        Step::Read,
    ]
}

/// Builds the browser for `step`. Tabs whose icon file is missing keep their letter.
pub(crate) fn browser(icons: Option<&Path>, step: &str) -> anyhow::Result<Browser> {
    let mut b = Browser::new("Personal");
    let personal = b.active_space().id();
    b.add_space("Work");
    b.add_space("Home");
    let everyday = step == "site-hero";
    let mut ids = Vec::new();
    for (section, url, title) in [
        (Section::Essentials, "https://mail.example.com/", "Mail"),
        (
            Section::Essentials,
            "https://calendar.example.com/",
            "Calendar",
        ),
        (Section::Essentials, "https://music.example.com/", "Music"),
        (Section::Essentials, "https://photos.example.com/", "Photos"),
        (
            Section::Pinned,
            "https://reader.example.com/",
            "Reading list",
        ),
        if everyday {
            (
                Section::Tabs,
                "https://github.com/Benglennon123/tandem",
                "Benglennon123/tandem",
            )
        } else {
            (
                Section::Tabs,
                "https://github.com/Benglennon123/tandem/pull/509",
                "Put the download first in the site hero and show a real review #509",
            )
        },
        (
            Section::Tabs,
            "https://news.ycombinator.com/",
            "Hacker News",
        ),
        (Section::Tabs, "https://www.youtube.com/", "YouTube"),
    ] {
        ids.push(b.add_tab(personal, section, url, title, false)?);
    }
    if everyday {
        b.activate(ids[5])?;
        add_icons(&mut b, icons)?;
        return Ok(b);
    }
    let onboarding = b.open_agent_tab(
        "claude",
        "http://localhost:3000/onboarding/invite",
        "Invite your team",
    );
    for done in steps() {
        b.push_step(onboarding, done)?;
    }
    if step != "site-you" {
        b.set_control(onboarding, Control::AwaitingApproval { ask: ask() })?;
    }
    if step == "site-working" {
        // You allowed it, so it clicks and lands on the invites sent.
        b.set_control(onboarding, Control::Agent)?;
        b.push_step(
            onboarding,
            Step::Clicked {
                target: Some(Target::new("button", "Send invites")),
            },
        )?;
        b.push_step(
            onboarding,
            Step::Landed {
                title: "Invites sent".into(),
                place: "localhost:3000/onboarding/done".to_owned(),
            },
        )?;
    }
    b.activate(match step {
        "site-card" | "site-working" => onboarding,
        _ => ids[5],
    })?;
    add_icons(&mut b, icons)?;
    Ok(b)
}

/// Gives each tab its icon from `dir`, when there is one. Tabs whose file is missing keep
/// their letter.
fn add_icons(b: &mut Browser, icons: Option<&Path>) -> anyhow::Result<()> {
    if let Some(dir) = icons {
        let all: Vec<_> = b
            .tabs()
            .filter_map(|t| Some((t.id, host(&t.url)?)))
            .collect();
        for (id, host) in all {
            if let Ok(png) = std::fs::read(dir.join(format!("{host}.png"))) {
                b.set_favicon(id, Some(Arc::from(png)))?;
            }
        }
    }
    Ok(())
}

/// The host of a URL, without a scheme, port or path.
fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', ':', '?', '#'])
        .next()
        .filter(|h| !h.is_empty())
        .map(str::to_owned)
}
