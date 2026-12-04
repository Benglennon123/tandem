//! The demo's spaces and tabs: the default set, an agent tab with its trail
//! (`--demo trail`), and recently closed tabs (`--demo closed`).

use tandem_ui_mac::model::{Browser, Section};

/// An agent tab that searched Wikipedia, shown with its trail.
pub(crate) fn trail_demo(b: &mut Browser, agent: &str) -> anyhow::Result<()> {
    use tandem_core::trail::{Step, Target};

    let tab = b.open_agent_tab(
        agent,
        "https://en.wikipedia.org/wiki/Tandem_bicycle#History",
        "Tandem bicycle - Wikipedia",
    );
    let wiki = "en.wikipedia.org/wiki";
    for step in [
        Step::Went {
            to: format!("{wiki}/Main_Page"),
        },
        Step::Landed {
            title: "Wikipedia, the free encyclopedia".into(),
            place: format!("{wiki}/Main_Page"),
        },
        Step::Read,
        Step::Typed {
            into: Some(Target::new("searchbox", "Search Wikipedia")),
            text: Some("tandem bicycle".into()),
            submitted: true,
        },
        Step::Landed {
            title: "Tandem bicycle - Wikipedia".into(),
            place: format!("{wiki}/Tandem_bicycle"),
        },
        Step::Read,
        Step::Clicked {
            target: Some(Target::new("link", "History")),
        },
        Step::Read,
    ] {
        b.push_step(tab, step)?;
    }
    b.activate(tab)?;
    Ok(())
}

/// Closes a few tabs: two of yours, one an agent closed, two archived and one
/// in another space, so the recently closed list shows every kind.
pub(crate) fn closed_demo(b: &mut Browser, agent: &str) -> anyhow::Result<()> {
    let home = b.active_space_index();
    anyhow::ensure!(b.switch_space(1), "the demo has a Work space");
    let work = b.open_tab("https://linear.app/team/issues", "Issues · Linear");
    b.close(work)?;
    anyhow::ensure!(b.switch_space(home), "the demo has a first space");
    let old = [
        b.open_tab(
            "https://en.wikipedia.org/wiki/Tandem_bicycle",
            "Tandem bicycle",
        ),
        b.open_tab("https://www.bbc.co.uk/weather", "BBC Weather"),
    ];
    b.close_many(&old);
    b.mark_archived(&old);
    let mine = b.open_tab(
        "https://doc.rust-lang.org/book/",
        "The Rust Programming Language",
    );
    b.close(mine)?;
    let theirs = b.open_agent_tab(agent, "https://github.com/tandem/pulls", "Pull requests");
    b.close(theirs)?;
    b.mark_closed_by_agent(theirs);
    let last = b.open_tab("https://news.ycombinator.com/", "Hacker News");
    b.close(last)?;
    Ok(())
}

/// Spaces and tabs to look at.
pub(crate) fn demo_browser() -> anyhow::Result<Browser> {
    let mut b = Browser::new("Personal");
    let personal = b.active_space().id();
    let work = b.add_space("Work");
    let research = b.add_space("Research");
    for (space, section, url, title) in [
        (
            personal,
            Section::Essentials,
            "https://mail.example.com/",
            "Mail",
        ),
        (
            personal,
            Section::Essentials,
            "https://calendar.example.com/",
            "Calendar",
        ),
        (
            personal,
            Section::Pinned,
            "https://music.example.com/",
            "Music",
        ),
        (
            personal,
            Section::Pinned,
            "https://notes.example.com/",
            "Notes",
        ),
        (
            personal,
            Section::Tabs,
            "https://news.ycombinator.com/",
            "Hacker News",
        ),
        (
            personal,
            Section::Tabs,
            "https://www.rust-lang.org/",
            "Rust Programming Language",
        ),
        (
            personal,
            Section::Tabs,
            "https://docs.rs/objc2",
            "objc2 - Rust",
        ),
        (
            personal,
            Section::Tabs,
            "https://en.wikipedia.org/wiki/Arc",
            "Arc - Wikipedia",
        ),
        (work, Section::Pinned, "https://github.com/", "GitHub"),
        (work, Section::Pinned, "https://linear.app/", "Linear"),
        (
            work,
            Section::Tabs,
            "https://github.com/Benglennon123/tandem",
            "tandem",
        ),
        (
            work,
            Section::Tabs,
            "https://developer.apple.com/documentation/appkit",
            "AppKit",
        ),
        (
            work,
            Section::Tabs,
            "https://bitbucket.org/chromiumembedded/cef",
            "CEF",
        ),
        (research, Section::Tabs, "https://arxiv.org/", "arXiv"),
        (
            research,
            Section::Tabs,
            "https://scholar.google.com/",
            "Google Scholar",
        ),
    ] {
        b.add_tab(space, section, url, title, false)?;
    }
    // Music and Notes share a folder in the Pinned section.
    let later: Vec<_> = b.active_space().pinned().to_vec();
    b.new_folder(&later, Section::Pinned, Some("Later"))?;
    // Two Rust pages share a folder in the tab list.
    let rust: Vec<_> = b.active_space().tabs()[1..3].to_vec();
    b.new_folder(&rust, Section::Tabs, Some("Rust"))?;
    // Two agent tabs: one an agent is driving, one where it asked for help.
    b.open_agent_tab("claude", "https://www.amazon.com/", "Amazon.com");
    let blocked = b.open_agent_tab("claude", "https://accounts.example.com/login", "Sign in");
    b.set_control(
        blocked,
        tandem_core::Control::AwaitingHuman {
            reason: "sign in to continue".to_owned(),
        },
    )?;
    let first = b.active_space().tabs()[0];
    b.activate(first)?;
    Ok(b)
}
