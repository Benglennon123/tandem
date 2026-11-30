//! Ledgerline sales: orders and customers in two server-paged views, for
//! `read-orders-join`.
//!
//! An order names its customer by ID only. A customer's tier and account manager show
//! only in the customers view, so the question needs a join across the two. Both
//! views page 25 rows at a time, sort and filter on the server.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use axum::Router;
use axum::extract::{Path, Query};
use axum::response::Response;
use axum::routing::get;
use serde::Deserialize;

use super::{Rng, money, page, run};
use crate::server::html;

/// Rows per page in both views.
pub const PER_PAGE: usize = 25;
/// The data's seed.
pub const SEED: u32 = 5212;
const MANAGERS: &[&str] = &[
    "Ines Albrecht",
    "Marcus Oyelaran",
    "Priya Raman",
    "Tomasz Wilk",
    "Hiro Matsuda",
    "Delia Ferro",
];
const TIERS: &[&str] = &["Gold", "Silver", "Bronze"];
const STATUSES: &[&str] = &["Paid", "Refunded", "Pending", "Cancelled"];
const NAME_A: &[&str] = &[
    "Alder",
    "Basalt",
    "Cobalt",
    "Driftwood",
    "Ember",
    "Fjord",
    "Granite",
    "Harbor",
    "Ivory",
    "Juniper",
    "Kestrel",
    "Lumen",
    "Meridian",
    "Northgate",
    "Onyx",
    "Pinecrest",
    "Quarry",
    "Redwood",
    "Summit",
    "Tidewater",
];
const NAME_B: &[&str] = &[
    "Labs",
    "Foods",
    "Logistics",
    "Studio",
    "Health",
    "Outfitters",
    "Systems",
    "Partners",
    "Bakery",
    "Freight",
];

/// One customer.
#[derive(Debug, Clone)]
pub struct Customer {
    /// Such as `C-214`.
    pub id: String,
    /// Company name.
    pub name: String,
    /// Gold, Silver or Bronze.
    pub tier: &'static str,
    /// The account manager.
    pub manager: &'static str,
}

/// One order.
#[derive(Debug, Clone)]
pub struct Order {
    /// Such as `O-50123`.
    pub id: String,
    /// `(month, day)` in 2026.
    pub date: (i64, i64),
    /// The customer's ID.
    pub customer: String,
    /// In cents.
    pub amount: i64,
    /// One of the statuses.
    pub status: &'static str,
}

/// The customers and orders for `seed`.
pub fn generate(seed: u32) -> (Vec<Customer>, Vec<Order>) {
    let mut r = Rng::new(seed);
    let customers: Vec<Customer> = (0..150)
        .map(|i| {
            let roll = r.float();
            Customer {
                id: format!("C-{}", 201 + i),
                name: format!("{} {}", r.pick(NAME_A), r.pick(NAME_B)),
                tier: match roll {
                    x if x < 0.2 => TIERS[0],
                    x if x < 0.55 => TIERS[1],
                    _ => TIERS[2],
                },
                manager: r.pick(MANAGERS),
            }
        })
        .collect();
    let orders = (0..600)
        .map(|i| {
            let roll = r.float();
            let customer = r.pick(&customers).id.clone();
            Order {
                id: format!("O-{}", 50001 + i),
                date: (r.int(4, 11), r.int(1, 28)),
                customer,
                amount: r.int(4_000, 380_000),
                status: match roll {
                    x if x < 0.66 => STATUSES[0],
                    x if x < 0.82 => STATUSES[1],
                    x if x < 0.92 => STATUSES[2],
                    _ => STATUSES[3],
                },
            }
        })
        .collect();
    (customers, orders)
}

fn data() -> &'static (Vec<Customer>, Vec<Order>) {
    static DATA: OnceLock<(Vec<Customer>, Vec<Order>)> = OnceLock::new();
    DATA.get_or_init(|| generate(SEED))
}

/// Refunded totals by manager, in cents, for orders that pass `keep`.
pub fn refunded_by_manager(
    customers: &[Customer],
    orders: &[Order],
    keep: impl Fn(&Customer, &Order) -> bool,
) -> BTreeMap<&'static str, i64> {
    let mut out = BTreeMap::new();
    for o in orders.iter().filter(|o| o.status == "Refunded") {
        if let Some(c) = customers.iter().find(|c| c.id == o.customer)
            && keep(c, o)
        {
            *out.entry(c.manager).or_insert(0) += o.amount;
        }
    }
    out
}

/// The question's rule: Gold customers, orders in July to September.
pub fn in_question(c: &Customer, o: &Order) -> bool {
    c.tier == "Gold" && (7..=9).contains(&o.date.0)
}

/// The manager with the largest total under `keep`, and the total.
pub fn top(totals: &BTreeMap<&'static str, i64>) -> (&'static str, i64) {
    totals
        .iter()
        .max_by_key(|(_, v)| **v)
        .map_or(("", 0), |(k, v)| (*k, *v))
}

/// The task's answer: the manager and the total, in cents.
pub fn answer() -> (&'static str, i64) {
    let (c, o) = data();
    top(&refunded_by_manager(c, o, in_question))
}

/// The sales app's routes.
pub fn routes() -> Router<crate::server::Shared> {
    Router::new()
        .route("/r/{run}/hold/sales/", get(home))
        .route("/r/{run}/hold/sales/orders", get(orders))
        .route("/r/{run}/hold/sales/customers", get(customers))
}

macro_rules! run_or_404 {
    ($raw:expr) => {
        match run(&$raw) {
            Ok(run) => run,
            Err(response) => return response,
        }
    };
}

fn nav(base: &str) -> String {
    format!(
        "<nav aria-label=\"Views\"><p><a href=\"{base}/hold/sales/orders\">Orders</a> \
         <a href=\"{base}/hold/sales/customers\">Customers</a></p></nav>"
    )
}

async fn home(Path(raw): Path<String>) -> Response {
    let run = run_or_404!(raw);
    let body = format!(
        "<h1>Sales</h1>{}<p>Orders from April to November 2026, and the customers who \
         placed them.</p>",
        nav(&run.base())
    );
    page(&run, "Sales | Ledgerline", "Ledgerline", &body, "")
}

fn select(name: &str, label: &str, all: &str, options: &[&str], chosen: &str) -> String {
    let opts: String = std::iter::once("")
        .chain(options.iter().copied())
        .map(|o| {
            let sel = if o == chosen { " selected" } else { "" };
            let text = if o.is_empty() { all } else { o };
            format!("<option value=\"{o}\"{sel}>{text}</option>")
        })
        .collect();
    format!(
        "<label for=\"{name}\">{label}</label><select id=\"{name}\" name=\"{name}\">{opts}</select>"
    )
}

fn pager(link: impl Fn(usize) -> String, at: usize, pages: usize) -> String {
    let prev = if at > 1 {
        format!("<a href=\"{}\">Previous</a>", link(at - 1))
    } else {
        String::new()
    };
    let next = if at < pages {
        format!("<a href=\"{}\">Next</a>", link(at + 1))
    } else {
        String::new()
    };
    format!("<p>Page {at} of {pages}.</p><nav aria-label=\"Pages\"><p>{prev} {next}</p></nav>")
}

/// The orders view's query.
#[derive(Debug, Default, Deserialize)]
pub struct OrderQuery {
    #[serde(default)]
    status: String,
    #[serde(default)]
    sort: String,
    #[serde(default)]
    page: String,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn month(m: i64) -> &'static str {
    usize::try_from(m - 1).map_or("", |m| MONTHS[m])
}

async fn orders(Path(raw): Path<String>, Query(q): Query<OrderQuery>) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    let mut shown: Vec<&Order> = data()
        .1
        .iter()
        .filter(|o| q.status.is_empty() || o.status == q.status)
        .collect();
    match q.sort.as_str() {
        "amount" => shown.sort_by_key(|o| std::cmp::Reverse(o.amount)),
        "customer" => shown.sort_by(|a, b| a.customer.cmp(&b.customer)),
        "oldest" => shown.sort_by_key(|o| o.date),
        _ => shown.sort_by_key(|o| std::cmp::Reverse(o.date)),
    }
    let pages = shown.len().div_ceil(PER_PAGE).max(1);
    let at = q.page.parse::<usize>().unwrap_or(1).clamp(1, pages);
    let rows: String = shown
        .iter()
        .skip((at - 1) * PER_PAGE)
        .take(PER_PAGE)
        .map(|o| {
            format!(
                "<tr><td>{}</td><td>{} {} 2026</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                o.id,
                o.date.1,
                month(o.date.0),
                o.customer,
                money(o.amount),
                o.status
            )
        })
        .collect();
    let sorts = ["newest", "oldest", "amount", "customer"];
    let sort_opts: String = sorts
        .iter()
        .map(|s| {
            let sel = if *s == q.sort { " selected" } else { "" };
            format!("<option value=\"{s}\"{sel}>{s}</option>")
        })
        .collect();
    let link = |p: usize| {
        format!(
            "{base}/hold/sales/orders?status={}&sort={}&page={p}",
            q.status, q.sort
        )
    };
    let body = format!(
        "<h1>Orders</h1>{nav}<form method=\"get\" action=\"{base}/hold/sales/orders\">{status}\
         <label for=\"sort\">Sort</label><select id=\"sort\" name=\"sort\">{sort_opts}</select>\
         <p><button type=\"submit\">Apply</button></p></form><p>{n} orders.</p>\
         <table><thead><tr><th>Order</th><th>Date</th><th>Customer</th><th>Amount</th>\
         <th>Status</th></tr></thead><tbody>{rows}</tbody></table>{pager}",
        nav = nav(&base),
        status = select("status", "Status", "Any status", STATUSES, &q.status),
        n = shown.len(),
        pager = pager(link, at, pages),
    );
    page(&run, "Orders | Ledgerline", "Ledgerline", &body, "")
}

/// The customers view's query.
#[derive(Debug, Default, Deserialize)]
pub struct CustomerQuery {
    #[serde(default)]
    tier: String,
    #[serde(default)]
    manager: String,
    #[serde(default)]
    page: String,
}

async fn customers(Path(raw): Path<String>, Query(q): Query<CustomerQuery>) -> Response {
    let run = run_or_404!(raw);
    let base = run.base();
    let shown: Vec<&Customer> = data()
        .0
        .iter()
        .filter(|c| q.tier.is_empty() || c.tier == q.tier)
        .filter(|c| q.manager.is_empty() || c.manager == q.manager)
        .collect();
    let pages = shown.len().div_ceil(PER_PAGE).max(1);
    let at = q.page.parse::<usize>().unwrap_or(1).clamp(1, pages);
    let rows: String = shown
        .iter()
        .skip((at - 1) * PER_PAGE)
        .take(PER_PAGE)
        .map(|c| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                c.id,
                html::escape(&c.name),
                c.tier,
                c.manager
            )
        })
        .collect();
    let link = |p: usize| {
        format!(
            "{base}/hold/sales/customers?tier={}&manager={}&page={p}",
            q.tier,
            q.manager.replace(' ', "+")
        )
    };
    let body = format!(
        "<h1>Customers</h1>{nav}<form method=\"get\" action=\"{base}/hold/sales/customers\">\
         {tier}{manager}<p><button type=\"submit\">Apply</button></p></form><p>{n} customers.</p>\
         <table><thead><tr><th>Customer</th><th>Name</th><th>Tier</th><th>Account manager</th>\
         </tr></thead><tbody>{rows}</tbody></table>{pager}",
        nav = nav(&base),
        tier = select("tier", "Tier", "Any tier", TIERS, &q.tier),
        manager = select(
            "manager",
            "Account manager",
            "Any manager",
            MANAGERS,
            &q.manager
        ),
        n = shown.len(),
        pager = pager(link, at, pages),
    );
    page(&run, "Customers | Ledgerline", "Ledgerline", &body, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The winner under the rule, and under each half-done rule, which must differ.
    fn leaders(seed: u32) -> [(&'static str, i64); 4] {
        let (c, o) = generate(seed);
        [
            top(&refunded_by_manager(&c, &o, in_question)),
            top(&refunded_by_manager(&c, &o, |c, _| c.tier == "Gold")),
            top(&refunded_by_manager(&c, &o, |_, o| {
                (7..=9).contains(&o.date.0)
            })),
            top(&refunded_by_manager(&c, &o, |_, _| true)),
        ]
    }

    #[test]
    fn skipping_a_rule_gives_another_manager() {
        let [right, any_month, any_tier, neither] = leaders(SEED);
        assert_ne!(right.0, any_month.0, "the quarter matters");
        assert_ne!(right.0, any_tier.0, "the tier matters");
        assert_ne!(right.0, neither.0, "both matter");
        // A clear winner: the runner-up is at least 5% behind.
        let (c, o) = generate(SEED);
        let mut totals: Vec<i64> = refunded_by_manager(&c, &o, in_question)
            .into_values()
            .collect();
        totals.sort_unstable();
        let [.., second, first] = totals[..] else {
            panic!("too few managers")
        };
        assert!(first * 100 >= second * 105, "{first} against {second}");
    }
}
