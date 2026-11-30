//! Checks that the generated fixture data still gives the answers the task files expect.

#![allow(clippy::unwrap_used)] // Helpers below are test-only but not `#[test]` fns.

use serde_json::Value;
use tandem_agentbench::check::Check;
use tandem_agentbench::task;

fn fixture(path: &str) -> Value {
    let full = tandem_agentbench::bench_dir().join("fixtures").join(path);
    serde_json::from_str(&std::fs::read_to_string(full).unwrap()).unwrap()
}

fn load(id: &str) -> task::Task {
    task::load_file(&tandem_agentbench::bench_dir().join(format!("tasks/{id}.toml"))).unwrap()
}

fn server_expect(id: &str) -> Value {
    match &load(id).check[0] {
        Check::Server { expect } => expect.clone(),
        other => panic!("{id} has a {} check first", other.kind()),
    }
}

#[test]
fn chore_count_matches_the_orders() {
    let orders = fixture("chore/orders/orders.json");
    let refunded = orders
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["date"].as_str().unwrap().starts_with("2026-03") && o["status"] == "Refunded")
        .count();
    match &load("chore-count").check[0] {
        Check::Answer { expect, .. } => assert_eq!(expect, &vec![refunded.to_string()]),
        other => panic!("unexpected {}", other.kind()),
    }
}

#[test]
fn chore_bulk_names_every_pending_order() {
    let orders = fixture("chore/orders/orders.json");
    let expect = server_expect("chore-bulk");
    let forms = expect["forms"].as_object().unwrap();
    for order in orders.as_array().unwrap() {
        let key = format!("order-{}", order["id"]);
        let target = order["customer"] == "Kofi Mensah" && order["status"] == "Pending";
        if target {
            assert_eq!(forms[&key]["status"], "shipped", "{key} should be shipped");
        } else if let Some(rule) = forms.get(&key) {
            assert_eq!(rule["$absent"], true, "{key} should be left alone");
        }
    }
}

#[test]
fn work_list_names_every_open_network_p1() {
    let data = fixture("work/list/incidents.json");
    let mut want: Vec<String> = data["incidents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| {
            i["group"] == "Network"
                && i["priority"].as_str().unwrap().starts_with('1')
                && ["New", "In progress", "On hold"].contains(&i["state"].as_str().unwrap())
        })
        .map(|i| i["number"].as_str().unwrap().to_owned())
        .collect();
    want.sort();
    let expect = server_expect("work-list");
    let mut got: Vec<String> = expect["work"]["changed"]["$unordered"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    got.sort();
    assert_eq!(got, want);
}

#[test]
fn the_design_lead_is_in_the_directory() {
    let team = fixture("spa/fetch/team.json");
    let lead = team["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["team"] == "Design" && p["role"] == "Lead")
        .unwrap();
    match &load("spa-fetch").check[0] {
        Check::Answer { expect, .. } => assert_eq!(expect[0], lead["email"].as_str().unwrap()),
        other => panic!("unexpected {}", other.kind()),
    }
}
