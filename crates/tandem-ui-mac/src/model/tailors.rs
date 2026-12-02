//! Tailors in the chrome, as plain data: the review card's words, the page's tailors
//! menu, and the rows of the Settings pane. See ADR 0052.
//!
//! A tailor looks the same whoever made it. Who wrote the code shows only on the
//! review card, so the human knows whose code they read.

use std::sync::atomic::{AtomicBool, Ordering};

use tandem_tailors::{Body, MadeBy, RunAt, SitePattern, Tailor, lint};

/// Whether this tandem has tailors on. The app sets it once at launch.
static ENABLED: AtomicBool = AtomicBool::new(false);

/// Shows tailors in the chrome: their Settings pane and command bar actions.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Whether the chrome shows tailors.
#[must_use]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// What the review card says and offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    /// The card's title.
    pub title: String,
    /// Who made it, where it runs, and what to read closely.
    pub message: String,
    /// The full CSS and JS, in mono. Nothing is folded away.
    pub code: String,
}

/// The review card's buttons.
pub const APPROVE: &str = "Approve";
/// Drops what waits.
pub const DISCARD: &str = "Discard";
/// Hides the card until the tailor changes or the page loads again.
pub const NOT_NOW: &str = "Not now";

fn who(made_by: &MadeBy) -> &str {
    match made_by {
        MadeBy::You => "You",
        MadeBy::Agent { name } => name,
    }
}

fn sites(body: &Body) -> String {
    let names: Vec<String> = body.sites.iter().map(ToString::to_string).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The review card for what waits on `tailor`, or `None` when nothing does.
#[must_use]
pub fn review(tailor: &Tailor) -> Option<Review> {
    let waiting = tailor.waiting.as_ref()?;
    let body = &waiting.body;
    let title = match &tailor.live {
        Some(live) => format!("Review a change to \u{201c}{}\u{201d}", live.name),
        None => format!("Review a tailor for {}", sites(body)),
    };
    let mut message = format!(
        "{} made \u{201c}{}\u{201d}. Once you approve it, it runs on {} every time you visit.",
        who(&waiting.made_by),
        body.name,
        sites(body),
    );
    if body.js.is_some() {
        message.push_str(" The page shows its CSS now. Its JS runs only once you approve it.");
    }
    let flags = lint(body);
    if !flags.is_empty() {
        message.push_str("\n\nRead closely:");
        for flag in flags {
            let part = if flag.part == "js" { "JS" } else { "CSS" };
            message.push_str(&format!("\n{part} line {}: {}", flag.line, flag.what));
        }
    }
    Some(Review {
        title,
        message,
        code: code(body),
    })
}

/// A tailor's code as the card shows it: the CSS, then the JS, each under a heading.
#[must_use]
pub fn code(body: &Body) -> String {
    let mut parts = Vec::new();
    if !body.css.trim().is_empty() {
        parts.push(format!("CSS\n{}", body.css.trim_end()));
    }
    if let Some(js) = &body.js {
        let when = match body.run_at {
            RunAt::Ready => "once the page is ready",
            RunAt::Start => "before the page's own scripts",
        };
        parts.push(format!("JS, {when}\n{}", js.trim_end()));
    }
    parts.join("\n\n")
}

/// The first tailor waiting for review on `url`'s page.
#[must_use]
pub fn waiting_on<'a>(tailors: &'a [Tailor], url: &str) -> Option<&'a Tailor> {
    tailors.iter().find(|t| {
        t.waiting
            .as_ref()
            .is_some_and(|w| w.body.sites.iter().any(|s| s.matches(url)))
    })
}

/// What a row of the page's tailors menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// Turns a tailor on or off.
    Toggle {
        /// Its ID.
        id: String,
        /// Whether it goes on.
        on: bool,
    },
    /// Shows the review card for a tailor.
    Review(String),
    /// Turns every tailor on the site off, or back on.
    SiteOff(bool),
    /// Reloads the page without tailors.
    ReloadWithout,
    /// Opens the Tailors pane of Settings.
    Settings,
}

/// One row of the page's tailors menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuRow {
    /// A row that does something.
    Item {
        /// Its words.
        title: String,
        /// Whether it shows a check.
        checked: bool,
        /// What it does, or `None` for a row that only says something.
        action: Option<MenuAction>,
    },
    /// A line between groups.
    Separator,
}

fn item(title: impl Into<String>, checked: bool, action: Option<MenuAction>) -> MenuRow {
    MenuRow::Item {
        title: title.into(),
        checked,
        action,
    }
}

/// The tailors menu for a page on `site`: each tailor with its switch, then the site's
/// switch, reloading without tailors, and Settings.
#[must_use]
pub fn page_menu(on_page: &[Tailor], site: &SitePattern, site_off: bool) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    for tailor in on_page {
        let row = match (&tailor.live, tailor.is_waiting()) {
            (None, _) => item(
                format!("Review \u{201c}{}\u{201d}\u{2026}", tailor.name()),
                false,
                Some(MenuAction::Review(tailor.id.clone())),
            ),
            (Some(live), waiting) => {
                let on = tailor.on;
                let title = if waiting {
                    format!("{} (a change waits)", live.name)
                } else {
                    live.name.clone()
                };
                item(
                    title,
                    on,
                    Some(MenuAction::Toggle {
                        id: tailor.id.clone(),
                        on: !on,
                    }),
                )
            }
        };
        rows.push(row);
        if tailor.live.is_some() && tailor.is_waiting() {
            let review = format!(
                "Review the change to \u{201c}{}\u{201d}\u{2026}",
                tailor.name()
            );
            rows.push(item(
                review,
                false,
                Some(MenuAction::Review(tailor.id.clone())),
            ));
        }
    }
    if on_page.is_empty() {
        rows.push(item(format!("No tailors for {site} yet"), false, None));
    } else {
        rows.push(MenuRow::Separator);
        let title = format!("Tailors on {site}");
        rows.push(item(title, !site_off, Some(MenuAction::SiteOff(!site_off))));
    }
    rows.push(MenuRow::Separator);
    rows.push(item(
        "Reload without tailors",
        false,
        Some(MenuAction::ReloadWithout),
    ));
    rows.push(item(
        "Tailor settings\u{2026}",
        false,
        Some(MenuAction::Settings),
    ));
    rows
}

/// One row of the Settings pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsRow {
    /// The tailor's ID.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The second line: its sites, or what waits.
    pub detail: String,
    /// Whether its switch shows on. A tailor still waiting has no switch.
    pub on: Option<bool>,
    /// Whether it waits for review.
    pub waiting: bool,
}

/// The Settings rows: tailors waiting for review first, then the rest in store order.
#[must_use]
pub fn settings_rows(tailors: &[Tailor]) -> Vec<SettingsRow> {
    let row = |t: &Tailor| {
        let body = t.body();
        let sites = body.map(sites).unwrap_or_default();
        let detail = match (&t.live, t.is_waiting()) {
            (None, _) => format!("{sites}, waiting for your review"),
            (Some(_), true) => format!("{sites}, a change waits for your review"),
            (Some(_), false) => sites,
        };
        SettingsRow {
            id: t.id.clone(),
            name: t.name().to_owned(),
            detail,
            on: t.live.as_ref().map(|_| t.on),
            waiting: t.is_waiting(),
        }
    };
    let waiting = tailors.iter().filter(|t| t.is_waiting()).map(row);
    let rest = tailors.iter().filter(|t| !t.is_waiting()).map(row);
    waiting.chain(rest).collect()
}

/// What the Settings pane says with no tailors yet.
pub const EMPTY: &str = "No tailors yet. Ask an agent to make one, such as \u{201c}hide Shorts \
     on YouTube\u{201d}. You review it here before it runs.";

#[cfg(test)]
mod tests {
    use tandem_tailors::Waiting;

    use super::*;

    fn body(name: &str, css: &str, js: Option<&str>) -> Body {
        Body {
            name: name.to_owned(),
            sites: vec![SitePattern::parse("www.youtube.com").unwrap()],
            css: css.to_owned(),
            js: js.map(str::to_owned),
            run_at: RunAt::Ready,
        }
    }

    fn claude() -> MadeBy {
        MadeBy::Agent {
            name: "claude".to_owned(),
        }
    }

    fn waiting(id: &str, body: Body, made_by: MadeBy) -> Tailor {
        Tailor::new(
            id.to_owned(),
            Waiting {
                body,
                made_by,
                at: 1,
            },
        )
    }

    fn approved(id: &str, body: Body) -> Tailor {
        let mut t = waiting(id, body, MadeBy::You);
        t.approve().unwrap();
        t
    }

    #[test]
    fn a_new_tailor_card_names_who_made_it_and_shows_all_its_code() {
        let t = waiting(
            "a",
            body("Hide Shorts", "a{}", Some("fetch('x')")),
            claude(),
        );
        let r = review(&t).unwrap();
        assert_eq!(r.title, "Review a tailor for www.youtube.com");
        assert!(
            r.message
                .starts_with("claude made \u{201c}Hide Shorts\u{201d}."),
            "{}",
            r.message
        );
        assert!(r.message.contains("Its JS runs only once you approve it."));
        assert!(
            r.message
                .ends_with("Read closely:\nJS line 1: sends data to a server")
        );
        assert_eq!(r.code, "CSS\na{}\n\nJS, once the page is ready\nfetch('x')");
    }

    #[test]
    fn a_change_card_names_the_tailor_it_changes() {
        let mut t = approved("a", body("Hide Shorts", "a{}", None));
        assert!(review(&t).is_none(), "nothing waits");
        t.waiting = Some(Waiting {
            body: body("Hide Shorts", "b{}", None),
            made_by: MadeBy::You,
            at: 2,
        });
        let r = review(&t).unwrap();
        assert_eq!(r.title, "Review a change to \u{201c}Hide Shorts\u{201d}");
        assert!(r.message.starts_with("You made"));
        assert!(!r.message.contains("Read closely"));
        assert_eq!(r.code, "CSS\nb{}");
    }

    #[test]
    fn copy_stays_calm() {
        let t = waiting("a", body("Hide Shorts", "a{}", Some("1")), claude());
        let r = review(&t).unwrap();
        for words in [&r.title, &r.message, &EMPTY.to_owned()] {
            assert!(!words.contains('!'), "{words}");
        }
    }

    #[test]
    fn the_page_finds_what_waits_for_it() {
        let list = [
            approved("a", body("A", "a{}", None)),
            waiting("b", body("B", "a{}", None), claude()),
        ];
        assert_eq!(
            waiting_on(&list, "https://www.youtube.com/x").unwrap().id,
            "b"
        );
        assert!(waiting_on(&list, "https://example.com/").is_none());
    }

    #[test]
    fn the_page_menu_lists_tailors_then_the_site() {
        let site = SitePattern::parse("www.youtube.com").unwrap();
        let mut off = approved("a", body("Hide Shorts", "a{}", None));
        off.on = false;
        let list = [off, waiting("b", body("Wide", "a{}", None), claude())];
        let rows = page_menu(&list, &site, false);
        let titles: Vec<String> = rows
            .iter()
            .map(|r| match r {
                MenuRow::Item { title, checked, .. } => {
                    format!("{title}{}", if *checked { " [x]" } else { "" })
                }
                MenuRow::Separator => "-".to_owned(),
            })
            .collect();
        assert_eq!(
            titles,
            [
                "Hide Shorts",
                "Review \u{201c}Wide\u{201d}\u{2026}",
                "-",
                "Tailors on www.youtube.com [x]",
                "-",
                "Reload without tailors",
                "Tailor settings\u{2026}",
            ]
        );
        let MenuRow::Item { action, .. } = &rows[0] else {
            panic!()
        };
        assert_eq!(
            action,
            &Some(MenuAction::Toggle {
                id: "a".to_owned(),
                on: true
            })
        );
        let empty = page_menu(&[], &site, false);
        assert!(matches!(&empty[0], MenuRow::Item { action: None, .. }));
        let MenuRow::Item { action, .. } = &page_menu(&list, &site, true)[3] else {
            panic!()
        };
        assert_eq!(action, &Some(MenuAction::SiteOff(false)));
    }

    #[test]
    fn settings_put_what_waits_first() {
        let list = [
            approved("a", body("A", "a{}", None)),
            waiting("b", body("B", "a{}", None), claude()),
        ];
        let rows = settings_rows(&list);
        assert_eq!(rows[0].id, "b");
        assert_eq!(rows[0].detail, "www.youtube.com, waiting for your review");
        assert_eq!(rows[0].on, None);
        assert_eq!(rows[1].on, Some(true));
        assert_eq!(rows[1].detail, "www.youtube.com");
    }
}
