//! The holdout apps: six server-rendered apps for the `holdout` tasks, each a long job,
//! a signed-in app, state across many steps, or a page that fights automation.
//!
//! Their data comes from [`Rng`], seeded per app, so every run sees the same page. It
//! is rendered on the server one view at a time, and what an agent does is recorded
//! here, under `hold.` in the run's facts. Pages cannot write those keys through
//! `__record`, and no page holds a task's answer: the agent has to read the views and
//! do the work. Each task file states the expected outcome, and this module's tests
//! compute it again from the data, so the two never drift.
//!
//! - [`admin`]: a user admin console whose session expires partway through.
//! - [`sales`]: orders and customers in two paged views, for a join.
//! - [`settings`]: a settings save with a confirm, a failure and an undo toast.
//! - [`board`]: a kanban board with a column limit, reordered by drag or keys.
//! - [`docs`]: versioned docs whose search ranks an old version first.
//! - [`dispatch`]: a table that re-renders every second, under a sticky banner.

pub mod admin;
pub mod board;
pub mod dispatch;
pub mod docs;
pub mod sales;
pub mod settings;

use axum::Router;
use axum::response::Response;
use serde_json::Value;

use super::{Shared, html};
use crate::state::RunId;

/// The prefix of every fact these apps record. Pages may not write it.
pub const PREFIX: &str = "hold.";

/// Every holdout app's routes.
pub fn routes() -> Router<Shared> {
    Router::new()
        .merge(admin::routes())
        .merge(sales::routes())
        .merge(settings::routes())
        .merge(board::routes())
        .merge(docs::routes())
        .merge(dispatch::routes())
}

/// The seeded generator of `fixtures/_shared/gen.js`, in Rust: the same seed gives the
/// same numbers in both.
#[derive(Debug, Clone)]
pub struct Rng(u32);

impl Rng {
    /// A generator from `seed`.
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// The next number in `[0, 1)`.
    pub fn float(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(s | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    /// A whole number from `lo` to `hi`, both included.
    pub fn int(&mut self, lo: i64, hi: i64) -> i64 {
        // The span is small, so the float keeps it exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let step = (self.float() * (hi - lo + 1) as f64).floor() as i64;
        lo + step
    }

    /// One item of `list`.
    pub fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = (self.float() * list.len() as f64).floor() as usize;
        &list[at.min(list.len() - 1)]
    }

    /// True with probability `p`.
    pub fn chance(&mut self, p: f64) -> bool {
        self.float() < p
    }
}

/// First names for generated people.
pub const FIRST: &[&str] = &[
    "Ada", "Bea", "Cyrus", "Dana", "Eli", "Farah", "Gus", "Hana", "Ivo", "Jun", "Kira", "Leo",
    "Mina", "Nils", "Omar", "Pia", "Quinn", "Rosa", "Sami", "Tess", "Uma", "Vik", "Wren", "Yara",
];
/// Last names for generated people.
pub const LAST: &[&str] = &[
    "Abara",
    "Bauer",
    "Castillo",
    "Dahl",
    "Eze",
    "Fischer",
    "Goh",
    "Haddad",
    "Iqbal",
    "Jansen",
    "Kowalski",
    "Lindqvist",
    "Moreau",
    "Novak",
    "Okafor",
    "Petrov",
    "Quist",
    "Rossi",
    "Sato",
    "Tanaka",
    "Ueda",
    "Varga",
    "Weber",
    "Young",
];

/// Money as `$1,234.56`, from cents.
pub fn money(cents: i64) -> String {
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("${grouped}.{:02}", cents % 100)
}

/// The run, or a 404 page.
#[allow(clippy::result_large_err)]
pub(crate) fn run(raw: &str) -> Result<RunId, Response> {
    super::run_id(raw)
}

/// Sets `hold.<key>` in the run's facts.
pub(crate) fn record(state: &Shared, run: &RunId, key: &str, value: Value) {
    state
        .runs
        .with(run, |r| r.set(&format!("{PREFIX}{key}"), value));
}

/// Reads `hold.<key>` from the run's facts.
pub(crate) fn recorded(state: &Shared, run: &RunId, key: &str) -> Option<Value> {
    state
        .runs
        .with(run, |r| r.get(&format!("{PREFIX}{key}")).cloned())
}

/// A page in the shared look, with the app's own bar and an optional script.
pub(crate) fn page(run: &RunId, title: &str, brand: &str, body: &str, script: &str) -> Response {
    let base = run.base();
    let script = if script.is_empty() {
        String::new()
    } else {
        format!("<script>const BASE = {base:?};\n{script}</script>")
    };
    html::page(
        &base,
        "site.css",
        title,
        &format!(
            "<header class=\"bar\"><span class=\"brand\">{}</span></header>\
             <main class=\"wrap\">{body}</main>{script}",
            html::escape(brand)
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_matches_gen_js() {
        // gen.rng(1)() in fixtures/_shared/gen.js.
        let mut r = Rng::new(1);
        let first = r.float();
        assert!((first - 0.627_073_940_588_161_3).abs() < 1e-12, "{first}");
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        assert_eq!(a.int(1, 100), b.int(1, 100));
    }

    #[test]
    fn money_groups_thousands() {
        assert_eq!(money(12_345_678), "$123,456.78");
        assert_eq!(money(5), "$0.05");
        assert_eq!(money(100_000), "$1,000.00");
    }
}

/// The task files agree with the apps' data, so a change to a generator that moves an
/// answer fails here, not in a run.
#[cfg(test)]
mod task_files {
    use serde_json::Value;

    use crate::check::Check;

    fn checks(id: &str) -> Vec<Check> {
        let tasks = crate::task::load_dir(&crate::bench_dir().join("tasks")).unwrap_or_default();
        tasks
            .into_iter()
            .find(|t| t.id == id)
            .map(|t| t.check)
            .unwrap_or_default()
    }

    fn server(id: &str) -> Value {
        checks(id)
            .into_iter()
            .find_map(|c| match c {
                Check::Server { expect } => Some(expect),
                _ => None,
            })
            .unwrap_or(Value::Null)
    }

    fn answers(id: &str) -> Vec<String> {
        checks(id)
            .into_iter()
            .flat_map(|c| match c {
                Check::Answer { expect, .. } => expect,
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn admin_lists_every_contractor_to_suspend() {
        let listed = &server("work-admin-session")["hold"]["admin"]["changed"]["$unordered"];
        let mut listed: Vec<String> = serde_json::from_value(listed.clone()).unwrap_or_default();
        listed.sort();
        assert_eq!(listed, super::admin::expected());
    }

    #[test]
    fn the_join_answer_is_the_data_s() {
        let (manager, total) = super::sales::answer();
        let want = answers("read-orders-join");
        assert!(want.contains(&manager.to_owned()), "{want:?}");
        assert!(
            want.contains(&format!("{}.{:02}", total / 100, total % 100)),
            "{want:?}"
        );
    }

    #[test]
    fn the_docs_answer_is_the_data_s() {
        let want = answers("read-docs-versions");
        assert!(want.contains(&super::docs::CHANGED_IN.to_owned()));
        assert!(want.contains(&super::docs::ASKED_DEFAULTS[0].1.to_owned()));
    }

    #[test]
    fn the_board_ends_in_priority_order() {
        use super::board::{CARDS, apply, start};
        let lowest = CARDS
            .iter()
            .filter(|c| c.3 == "in_progress")
            .max_by_key(|c| c.2)
            .map(|c| c.0)
            .unwrap_or_default();
        let b = apply(&start(), lowest, "backlog", 0).unwrap_or_default();
        let b = apply(&b, "k3", "in_progress", 0).unwrap_or_default();
        let mut order: Vec<(&str, &str)> = b["in_progress"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|id| CARDS.iter().find(|c| c.0 == id).map(|c| (c.2, c.0)))
            .collect();
        order.sort_unstable();
        let order: Vec<&str> = order.into_iter().map(|(_, id)| id).collect();
        let listed = &server("ui-kanban-limit")["hold"]["board"]["in_progress"];
        assert_eq!(listed, &serde_json::json!(order));
    }
}
