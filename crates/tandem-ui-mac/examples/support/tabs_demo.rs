//! Tabs for the chrome screenshots: an agent tab with its trail, and closed tabs.

use tandem_ui_mac::model::Browser;

// An agent tab that searched Wikipedia, shown with its trail.
pub(super) fn trail(b: &mut Browser, agent: &str) -> anyhow::Result<()> {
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

// An agent books a table and asks before it completes the booking. With
// `answered`, the human allowed it and the agent clicked.
pub(super) fn approval(b: &mut Browser, agent: &str, answered: bool) -> anyhow::Result<()> {
    use tandem_core::trail::{Step, Target};
    use tandem_core::{Answer, Ask, AskKind, Control};

    let tab = b.open_agent_tab(
        agent,
        "https://www.opentable.co.uk/booking/details",
        "OpenTable - Complete your booking",
    );
    let booking = "www.opentable.co.uk/booking";
    for step in [
        Step::Went {
            to: "www.opentable.co.uk/s".into(),
        },
        Step::Typed {
            into: Some(Target::new("textbox", "Location, Restaurant or Cuisine")),
            text: Some("italian soho".into()),
            submitted: true,
        },
        Step::Clicked {
            target: Some(Target::new("link", "19:30")),
        },
        Step::Landed {
            title: "OpenTable - Complete your booking".into(),
            place: format!("{booking}/details"),
        },
        Step::Read,
    ] {
        b.push_step(tab, step)?;
    }
    let ask = Ask {
        kind: AskKind::Commit,
        what: "click \"Complete booking\"".into(),
        site: "opentable.co.uk".into(),
        payment: false,
    };
    b.set_control(tab, Control::AwaitingApproval { ask })?;
    if answered {
        b.answer_approval(tab, Answer::Once);
        b.set_control(tab, Control::Agent)?;
        b.push_step(
            tab,
            Step::Clicked {
                target: Some(Target::new("button", "Complete booking")),
            },
        )?;
    }
    b.activate(tab)?;
    Ok(())
}

// Closes a few tabs: two of yours, one an agent closed, two archived and one
// in another space, so the recently closed list shows every kind.
pub(super) fn closed(b: &mut Browser, agent: &str) -> anyhow::Result<()> {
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
