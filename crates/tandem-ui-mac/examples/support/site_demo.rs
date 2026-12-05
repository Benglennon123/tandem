//! The website hero: you browse in your own tabs while Claude books a table in one of
//! its own, then asks before it completes the booking. Five moments, one per demo:
//!
//! - `--demo site-you`: you are on the tandem website, Claude works in the tray.
//! - `--demo site-news`: you have moved on to Hacker News.
//! - `--demo site-asks`: Claude's tab waits on you to approve the booking.
//! - `--demo site-card`: you opened Claude's tab, and the approval card asks.
//! - `--demo site-working`: you allowed it, and Claude carries on in its tab.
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
    "site-you",
    "site-news",
    "site-asks",
    "site-card",
    "site-working",
];

/// What Claude asks to do, in every step that asks.
fn ask() -> Ask {
    Ask {
        kind: AskKind::Commit,
        what: "click \"Complete booking\"".to_owned(),
        site: "opentable.co.uk".to_owned(),
        payment: false,
    }
}

/// What Claude did before it asks: found a table for two at 19:30 and filled in the
/// booking, all but its last click.
fn steps() -> Vec<Step> {
    let search = "www.opentable.co.uk/s";
    let booking = "www.opentable.co.uk/booking";
    vec![
        Step::Went {
            to: search.to_owned(),
        },
        Step::Typed {
            into: Some(Target::new("textbox", "Location, Restaurant or Cuisine")),
            text: Some("italian soho".into()),
            submitted: true,
        },
        Step::Landed {
            title: "Restaurant Booking Availability | OpenTable".into(),
            place: search.to_owned(),
        },
        Step::ReadPart {
            part: None,
            query: Some("a table for 2 at 19:30".into()),
        },
        Step::Clicked {
            target: Some(Target::new("link", "19:30")),
        },
        Step::Landed {
            title: "Pasta Evangelists Soho".into(),
            place: format!("{booking}/specials"),
        },
        Step::Clicked {
            target: Some(Target::new("button", "Standard booking")),
        },
        Step::Landed {
            title: "OpenTable - Complete your booking".into(),
            place: format!("{booking}/details"),
        },
        Step::Read,
    ]
}

/// Builds the browser for `step`. Tabs whose icon file is missing keep their letter.
pub(crate) fn browser(icons: Option<&Path>, step: &str) -> anyhow::Result<Browser> {
    let mut b = Browser::new("Personal");
    let personal = b.active_space().id();
    b.add_space("Work");
    b.add_space("Home");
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
        (
            Section::Tabs,
            "https://tandem-browser.com/",
            "tandem, a calm Mac browser",
        ),
        (
            Section::Tabs,
            "https://news.ycombinator.com/",
            "Hacker News",
        ),
        (Section::Tabs, "https://www.youtube.com/", "YouTube"),
    ] {
        ids.push(b.add_tab(personal, section, url, title, false)?);
    }
    let table = b.open_agent_tab(
        "claude",
        "https://www.opentable.co.uk/booking/details",
        "Table for 2, Fri 19:30",
    );
    for done in steps() {
        b.push_step(table, done)?;
    }
    if step != "site-you" && step != "site-news" {
        b.set_control(table, Control::AwaitingApproval { ask: ask() })?;
    }
    if step == "site-working" {
        // You allowed it, so it clicks and carries on.
        b.set_control(table, Control::Agent)?;
        b.push_step(
            table,
            Step::Clicked {
                target: Some(Target::new("button", "Complete booking")),
            },
        )?;
    }
    b.activate(match step {
        "site-you" => ids[5],
        "site-card" | "site-working" => table,
        _ => ids[6],
    })?;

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
    Ok(b)
}

/// Shows the approval card over the page on screen, as the shell does for an ask.
pub(crate) fn card(
    mtm: objc2::MainThreadMarker,
    window: &objc2_app_kit::NSWindow,
    browsers: &tandem_ui_mac::mac::PlaceholderBrowsers,
) -> anyhow::Result<tandem_ui_mac::mac::TabPrompt> {
    use anyhow::Context as _;
    use tandem_ui_mac::mac::{PromptSpec, TabPrompt};
    use tandem_ui_mac::model::approval;

    if let Some(root) = window.contentView() {
        root.layoutSubtreeIfNeeded();
    }
    let over = browsers
        .borrow()
        .iter()
        .find(|v| v.window().is_some() && !v.isHiddenOrHasHiddenAncestor())
        .cloned()
        .context("no placeholder page on screen")?;
    let copy = approval::copy(&ask());
    let spec = PromptSpec {
        code: None,
        agent: Some("Claude".to_owned()),
        title: copy.title,
        message: copy.message,
        fields: Vec::new(),
        accept: copy.accept.to_owned(),
        decline: Some(copy.decline.to_owned()),
        also: copy.also.map(str::to_owned),
        modal: false,
        takes_focus: false,
    };
    Ok(TabPrompt::show(mtm, &over, &spec, Box::new(|_, _| {})))
}

/// The host of a URL, without a scheme, port or path.
fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', ':', '?', '#'])
        .next()
        .filter(|h| !h.is_empty())
        .map(str::to_owned)
}
