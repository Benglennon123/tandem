//! The agents page model, fed as the shell feeds it.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tandem_core::agents::{AgentEvent, AgentNews};
use tandem_core::trail::{Step, Target};
use tandem_core::{AgentId, Control, TabId};
use tandem_history::{AgentLine, AgentTask};

use super::*;

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000_000 + secs)
}

fn news(c: &mut AgentCenter, agent: AgentId, event: AgentEvent, secs: u64) -> Vec<Write> {
    c.news(AgentNews { agent, event }, at(secs))
}

/// A center with "claude" connected and holding one tab it opened.
fn one() -> (AgentCenter, AgentId, TabId) {
    let mut c = AgentCenter::default();
    let id = AgentId::new();
    let tab = TabId::new();
    news(
        &mut c,
        id,
        AgentEvent::Connected {
            name: "claude".into(),
        },
        0,
    );
    news(&mut c, id, AgentEvent::Holds { tab, taken: false }, 1);
    (c, id, tab)
}

fn texts(c: &AgentCenter, id: AgentId) -> Vec<String> {
    c.agent(id)
        .unwrap()
        .lines
        .iter()
        .map(|l| l.text.clone())
        .collect()
}

#[test]
fn a_connection_starts_a_task_and_its_steps_are_kept() {
    let mut c = AgentCenter::default();
    let id = AgentId::new();
    let tab = TabId::new();
    let start = news(
        &mut c,
        id,
        AgentEvent::Connected {
            name: "claude".into(),
        },
        0,
    );
    assert!(
        matches!(&start[..], [Write::Start(t)] if t.key == id.to_string() && t.agent == "claude")
    );
    news(&mut c, id, AgentEvent::Holds { tab, taken: false }, 1);
    news(
        &mut c,
        id,
        AgentEvent::CallStarted {
            tool: "execute".into(),
        },
        2,
    );
    let went = c.step(
        tab,
        &Step::Went {
            to: "example.com/a".into(),
        },
        at(3),
    );
    assert!(
        matches!(&went[..], [Write::Line { line, .. }] if line.run == 1 && line.kind == "step")
    );
    c.step(tab, &Step::Read, at(4));
    c.step(tab, &Step::Read, at(5));
    news(
        &mut c,
        id,
        AgentEvent::CallEnded {
            ok: true,
            ms: 6_200,
        },
        6,
    );
    assert_eq!(
        texts(&c, id),
        [
            "claude opened this tab",
            "went to example.com/a",
            "read the page",
            "6 s"
        ]
    );
    let held = &c.agent(id).unwrap().tabs[0];
    assert_eq!(held.latest.as_deref(), Some("read the page"));
    // A step in a tab no agent holds is not anyone's.
    assert!(c.step(TabId::new(), &Step::Read, at(7)).is_empty());
}

#[test]
fn typed_secrets_stay_hidden_as_the_broker_left_them() {
    let (mut c, id, tab) = one();
    let field = Some(Target::new("textbox", "Password"));
    let writes = c.step(
        tab,
        &Step::Typed {
            into: field,
            text: None,
            submitted: true,
        },
        at(2),
    );
    let Write::Line { line, .. } = &writes[0] else {
        panic!("a line");
    };
    assert_eq!(line.text, "typed into Password and pressed Enter");
    assert_eq!(texts(&c, id)[1], line.text);
}

#[test]
fn control_changes_and_needs_you() {
    let (mut c, id, tab) = one();
    let wait = Control::AwaitingHuman {
        reason: "sign in".into(),
    };
    c.control(tab, &wait, at(2));
    c.control(tab, &wait, at(3));
    assert_eq!(c.needs_you(), [(id, tab, "claude · sign in".to_owned())]);
    let rows = list_rows(&c);
    assert_eq!(rows[0], ListRow::Rules { picked: false });
    assert_eq!(rows[2], ListRow::Heading("Needs you"));
    assert!(matches!(
        &rows[5],
        ListRow::Agent {
            dot: Dot::NeedsYou,
            ..
        }
    ));
    assert!(matches!(&rows[5], ListRow::Agent { status, title, .. }
        if status == "needs you" && title == "Claude"));
    c.control(tab, &Control::Agent, at(4));
    assert!(c.needs_you().is_empty());
    assert_eq!(
        texts(&c, id),
        [
            "claude opened this tab",
            "asked for you: sign in",
            "back to claude"
        ]
    );
}

#[test]
fn pause_resume_and_stop_read_as_the_humans_acts() {
    let (mut c, id, tab) = one();
    news(&mut c, id, AgentEvent::Paused, 2);
    c.pick = Some(Pick::Agent(id));
    let (head, _) = body_rows(&c, &[], at(10)).unwrap();
    assert_eq!(head.status, "claude · paused");
    assert_eq!(head.facts[0].label, "tab");
    assert_eq!(head.halt, Some(HaltButton::Resume));
    assert_eq!(head.dot, Dot::Paused);
    news(&mut c, id, AgentEvent::Resumed, 3);
    let stop = news(&mut c, id, AgentEvent::Stopped, 4);
    assert!(matches!(
        stop.last(),
        Some(Write::End {
            ending: "stopped",
            ..
        })
    ));
    // The broker lets go after a stop. That adds no line, and Gone adds no end.
    news(&mut c, id, AgentEvent::LetGo { tab }, 5);
    assert!(news(&mut c, id, AgentEvent::Gone, 6).is_empty());
    assert_eq!(
        texts(&c, id),
        [
            "claude opened this tab",
            "you paused claude",
            "you resumed claude",
            "you stopped claude"
        ]
    );
    let (head, rows) = body_rows(&c, &[], at(10)).unwrap();
    assert_eq!(head.status, "claude · stopped");
    assert!(head.halt.is_none() && !head.stop);
    assert_eq!(rows[1], BodyRow::Note("Holds no tabs"));
}

#[test]
fn letting_go_while_connected_says_how() {
    let (mut c, id, tab) = one();
    let yours = TabId::new();
    news(
        &mut c,
        id,
        AgentEvent::Holds {
            tab: yours,
            taken: true,
        },
        2,
    );
    news(&mut c, id, AgentEvent::LetGo { tab: yours }, 3);
    news(&mut c, id, AgentEvent::LetGo { tab }, 4);
    let ended = news(&mut c, id, AgentEvent::Gone, 5);
    assert!(matches!(
        &ended[..],
        [Write::Line { .. }, Write::End { ending: "gone", .. }]
    ));
    assert_eq!(
        texts(&c, id),
        [
            "claude opened this tab",
            "claude took this tab from you",
            "gave your tab back",
            "closed a tab",
            "claude is done"
        ]
    );
}

#[test]
fn the_body_lists_tabs_rules_and_runs() {
    let (mut c, id, tab) = one();
    news(
        &mut c,
        id,
        AgentEvent::CallStarted {
            tool: "execute".into(),
        },
        2,
    );
    c.step(
        tab,
        &Step::Clicked {
            target: Some(Target::new("link", "History")),
        },
        at(3),
    );
    news(&mut c, id, AgentEvent::CallEnded { ok: false, ms: 300 }, 4);
    news(
        &mut c,
        id,
        AgentEvent::CallStarted {
            tool: "execute".into(),
        },
        5,
    );
    c.step(tab, &Step::Read, at(6));
    c.open();
    let (head, rows) = body_rows(&c, &[], at(10)).unwrap();
    assert_eq!(head.status, "claude · working");
    assert_eq!((head.halt, head.stop), (Some(HaltButton::Pause), true));
    assert_eq!(
        rows[1],
        BodyRow::Tab {
            tab,
            state: "working".into(),
            waiting: false,
            latest: Some("read the page".into()),
            working: true,
            action: Some(TabAction::TakeOver),
        }
    );
    assert_eq!(rows[2], BodyRow::Section("Site rules"));
    assert_eq!(
        rows[3],
        BodyRow::Note("No site rules yet. Rules you set for its sites show here.")
    );
    assert_eq!(rows[4], BodyRow::Section("History"));
    assert!(matches!(rows[5], BodyRow::Task { steps: 2, .. }));
    let runs: Vec<&BodyRow> = rows
        .iter()
        .filter(|r| matches!(r, BodyRow::Run { .. }))
        .collect();
    assert_eq!(
        runs,
        [
            &BodyRow::Run {
                number: 1,
                how: "under a second, failed".into(),
                live: false
            },
            &BodyRow::Run {
                number: 2,
                how: "running".into(),
                live: true
            }
        ]
    );
    let last = rows.last().unwrap();
    assert!(
        matches!(last, BodyRow::Line { latest: true, indent: true, tab: Some(t), .. } if *t == tab)
    );

    let rule = SiteRule {
        site: "github.com".into(),
        text: "ask before pushing".into(),
    };
    let (_, rows) = body_rows(&c, std::slice::from_ref(&rule), at(10)).unwrap();
    assert_eq!(rows[3], BodyRow::Rule(rule));
}

#[test]
fn the_human_takes_over_and_hands_back_from_a_row() {
    let (mut c, id, tab) = one();
    c.control(tab, &Control::Human, at(2));
    c.choose(Pick::Agent(id));
    let (_, rows) = body_rows(&c, &[], at(10)).unwrap();
    assert!(matches!(
        &rows[1],
        BodyRow::Tab {
            action: Some(TabAction::HandBack),
            working: false,
            ..
        }
    ));
}

#[test]
fn the_page_opens_on_who_needs_you_then_the_latest() {
    let (mut c, first, _) = one();
    let second = AgentId::new();
    let tab = TabId::new();
    news(
        &mut c,
        second,
        AgentEvent::Connected {
            name: "codex".into(),
        },
        10,
    );
    news(&mut c, second, AgentEvent::Holds { tab, taken: false }, 11);
    c.open();
    assert_eq!(c.pick(), Some(&Pick::Agent(second)));
    c.choose(Pick::Agent(first));
    c.open();
    assert_eq!(c.pick(), Some(&Pick::Agent(first)));
    c.control(
        tab,
        &Control::AwaitingHuman {
            reason: String::new(),
        },
        at(12),
    );
    c.open();
    assert_eq!(c.pick(), Some(&Pick::Agent(second)));
    assert_eq!(c.needs_you()[0].2, "codex · needs you");
}

#[test]
fn earlier_tasks_come_from_the_profile() {
    let (mut c, live, _) = one();
    let task = |key: &str, ending: Option<&str>| AgentTask {
        key: key.into(),
        agent: "claude".into(),
        started: at(0),
        ended: None,
        ending: ending.map(str::to_owned),
    };
    c.set_earlier(vec![
        task(&live.to_string(), None),
        task("old", Some("stopped")),
    ]);
    assert_eq!(c.earlier().len(), 1);
    let rows = list_rows(&c);
    assert_eq!(rows[rows.len() - 2], ListRow::Heading("Earlier"));
    assert_eq!(c.choose(Pick::Earlier("old".into())), Some("old".into()));
    let (head, rows) = body_rows(&c, &[], at(10)).unwrap();
    assert_eq!(head.status, "claude · you stopped it");
    assert!(head.agent.is_none());
    assert_eq!(rows[1], BodyRow::Note("Reading"));
    let line = |run, kind: &str, text: &str| AgentLine {
        at: at(1),
        run,
        tab: Some("gone".into()),
        kind: kind.into(),
        text: text.into(),
    };
    c.set_earlier_lines(
        "old",
        vec![line(1, "step", "read the page"), line(1, "run", "4 s")],
    );
    assert_eq!(c.choose(Pick::Earlier("old".into())), None);
    let (_, rows) = body_rows(&c, &[], at(10)).unwrap();
    assert_eq!(
        rows[1],
        BodyRow::Task {
            started: at(0),
            steps: 1
        }
    );
    assert_eq!(
        rows[2],
        BodyRow::Run {
            number: 1,
            how: "4 s".into(),
            live: false
        }
    );
    assert!(matches!(&rows[3], BodyRow::Line { tab: None, .. }));
    c.clear_earlier();
    assert!(c.pick().is_none() && c.earlier().is_empty());
}

#[test]
fn long_histories_are_capped_and_counted() {
    let (mut c, id, tab) = one();
    for i in 0..MAX_LINES + 5 {
        c.step(
            tab,
            &Step::Went {
                to: format!("example.com/{i}"),
            },
            at(2),
        );
    }
    let agent = c.agent(id).unwrap();
    assert_eq!((agent.lines.len(), agent.dropped), (MAX_LINES, 6));
    c.choose(Pick::Agent(id));
    let (_, rows) = body_rows(&c, &[], at(10)).unwrap();
    let earlier = rows.iter().find_map(|r| match r {
        BodyRow::Earlier(n) => Some(*n),
        _ => None,
    });
    assert_eq!(earlier, Some(6 + MAX_LINES - MAX_SHOWN));
}

#[test]
fn site_rules_lead_the_list_and_stay_picked() {
    let mut c = AgentCenter::default();
    let own = |rules, connect| {
        [
            ListRow::Rules { picked: rules },
            ListRow::Connect { picked: connect },
        ]
    };
    assert_eq!(
        list_rows(&c),
        own(false, true),
        "with no agents yet, the page is on connecting one"
    );
    assert_eq!(c.choose(Pick::Rules), None);
    assert_eq!(list_rows(&c), own(true, false));
    assert!(
        body_rows(&c, &[], at(1)).is_none(),
        "the rules have no agent head"
    );
    let (mut c, _, tab) = one();
    c.choose(Pick::Rules);
    c.open();
    assert_eq!(c.pick(), Some(&Pick::Rules), "opening keeps the rules");
    c.control(
        tab,
        &Control::AwaitingHuman {
            reason: String::new(),
        },
        at(5),
    );
    c.open();
    assert!(
        matches!(c.pick(), Some(Pick::Agent(_))),
        "an agent that needs you still comes first"
    );
}

#[test]
fn connecting_shows_until_there_is_an_agent_to_show() {
    let mut c = AgentCenter::default();
    c.open();
    assert!(c.on_connect());
    assert!(body_rows(&c, &[], at(1)).is_none());
    let (mut c, id, _) = one();
    assert!(c.on_connect(), "an agent coming in does not turn the page");
    c.open();
    assert_eq!(c.pick(), Some(&Pick::Agent(id)));
    c.choose(Pick::Connect);
    c.open();
    assert!(c.on_connect(), "opening keeps the pick");
}

#[test]
fn the_task_goes_to_every_tab_the_agent_holds() {
    let (mut c, id, tab) = one();
    assert_eq!(c.task_of(id), None);
    let task = AgentEvent::Task {
        task: "Booking a table".into(),
    };
    assert!(news(&mut c, id, task, 2).is_empty());
    let second = TabId::new();
    news(
        &mut c,
        id,
        AgentEvent::Holds {
            tab: second,
            taken: true,
        },
        3,
    );
    assert_eq!(c.task_of(id), Some(("Booking a table", vec![tab, second])));
    assert_eq!(c.task_of(AgentId::new()), None);
}
