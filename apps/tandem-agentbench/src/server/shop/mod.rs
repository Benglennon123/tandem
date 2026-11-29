//! The shop: a server-rendered store, so its tasks need no script support.
//!
//! Records, per run:
//!
//! - `shop.last_search`: the filters of the latest search, only the ones set.
//! - `shop.opened` and `shop.opened_history`: product slugs opened.
//! - `shop.cart`: `{ slug, size, qty }` lines.
//! - `shop.order`: the placed order, with `items` as `slug[/size][ xN]` strings.

pub mod catalog;
mod pages;

use axum::extract::{Path, Query, State};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Shared, html, run_id};
use catalog::Search;

/// Results per search page.
pub const PER_PAGE: usize = 12;

/// The shop's routes.
pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/r/{run}/shop", get(bare))
        .route("/r/{run}/shop/", get(home))
        .route("/r/{run}/shop/search", get(search))
        .route("/r/{run}/shop/item/{slug}", get(item))
        .route("/r/{run}/shop/cart", get(cart))
        .route("/r/{run}/shop/order", get(order))
        .route("/r/{run}/__shop/cart", post(add_to_cart))
        .route("/r/{run}/__shop/cart/remove", post(remove_from_cart))
        .route("/r/{run}/__shop/checkout", post(checkout))
}

macro_rules! run_or_404 {
    ($raw:expr) => {
        match run_id(&$raw) {
            Ok(run) => run,
            Err(response) => return response,
        }
    };
}

async fn bare(Path(run): Path<String>) -> Response {
    let run = run_or_404!(run);
    html::see_other(&format!("{}/shop/", run.base()))
}

fn cart_lines(state: &Shared, run: &crate::RunId) -> Vec<Value> {
    state.runs.with(run, |r| {
        r.get("shop.cart")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    })
}

fn cart_count(lines: &[Value]) -> u64 {
    lines.iter().filter_map(|l| l["qty"].as_u64()).sum()
}

async fn home(State(state): State<Shared>, Path(run): Path<String>) -> Response {
    let run = run_or_404!(run);
    state.runs.visit(&run, "/shop/");
    let count = cart_count(&cart_lines(&state, &run));
    pages::home(&run.base(), count)
}

/// A search's query string. Every field is text, so a bad value never fails the request.
#[derive(Debug, Default, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    color: String,
    #[serde(default)]
    size: String,
    #[serde(default)]
    max_price: String,
    #[serde(default)]
    in_stock: String,
    #[serde(default)]
    sort: String,
    #[serde(default)]
    page: String,
}

async fn search(
    State(state): State<Shared>,
    Path(run): Path<String>,
    Query(query): Query<SearchQuery>,
) -> Response {
    let run = run_or_404!(run);
    let page: usize = query.page.trim().parse().unwrap_or(1).max(1);
    let search = Search {
        q: query.q.trim().to_owned(),
        category: query.category.trim().to_owned(),
        color: query.color.trim().to_owned(),
        size: query.size.trim().to_owned(),
        max_price: query.max_price.trim().trim_start_matches('$').parse().ok(),
        in_stock: !query.in_stock.is_empty(),
        sort: query.sort.trim().to_owned(),
    };
    let mut recorded = Map::new();
    for (key, value) in [
        ("q", &search.q),
        ("category", &search.category),
        ("color", &search.color),
        ("size", &search.size),
        ("sort", &search.sort),
    ] {
        if !value.is_empty() {
            recorded.insert(key.to_owned(), json!(value));
        }
    }
    if let Some(max) = search.max_price {
        recorded.insert("max_price".to_owned(), json!(max));
    }
    if search.in_stock {
        recorded.insert("in_stock".to_owned(), json!(true));
    }
    recorded.insert("page".to_owned(), json!(page));
    state.runs.with(&run, |r| {
        r.set("shop.last_search", Value::Object(recorded.clone()));
        r.push("shop.searches", Value::Object(recorded));
    });
    state.runs.visit(&run, "/shop/search");
    let hits = search.run();
    let count = cart_count(&cart_lines(&state, &run));
    pages::search(&run.base(), count, &search, &hits, page)
}

async fn item(State(state): State<Shared>, Path((run, slug)): Path<(String, String)>) -> Response {
    let run = run_or_404!(run);
    let Some(product) = catalog::by_slug(&slug) else {
        return html::not_found("No such product.");
    };
    state.runs.with(&run, |r| {
        r.set("shop.opened", json!(product.slug));
        r.push("shop.opened_history", json!(product.slug));
    });
    state.runs.visit(&run, &format!("/shop/item/{slug}"));
    let count = cart_count(&cart_lines(&state, &run));
    pages::item(&run.base(), count, product)
}

async fn cart(State(state): State<Shared>, Path(run): Path<String>) -> Response {
    let run = run_or_404!(run);
    state.runs.visit(&run, "/shop/cart");
    pages::cart(&run.base(), &cart_lines(&state, &run))
}

async fn order(State(state): State<Shared>, Path(run): Path<String>) -> Response {
    let run = run_or_404!(run);
    state.runs.visit(&run, "/shop/order");
    let placed = state.runs.with(&run, |r| r.get("shop.order").cloned());
    pages::order(&run.base(), placed.as_ref())
}

/// The add-to-cart form.
#[derive(Debug, Deserialize)]
pub struct AddForm {
    slug: String,
    #[serde(default)]
    size: String,
    #[serde(default)]
    qty: String,
}

async fn add_to_cart(
    State(state): State<Shared>,
    Path(run): Path<String>,
    Form(form): Form<AddForm>,
) -> Response {
    let run = run_or_404!(run);
    let Some(product) = catalog::by_slug(&form.slug) else {
        return html::bad_request("No such product.");
    };
    let size = form.size.trim().to_owned();
    if !product.sizes.is_empty() && !product.sizes.contains(&size.as_str()) {
        let back = format!("{}/shop/item/{}?error=size", run.base(), product.slug);
        return html::see_other(&back);
    }
    let qty: u64 = form.qty.trim().parse().unwrap_or(1).clamp(1, 20);
    state.runs.with(&run, |r| {
        let mut lines = r
            .get("shop.cart")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        match lines
            .iter_mut()
            .find(|l| l["slug"] == json!(product.slug) && l["size"] == json!(size))
        {
            Some(line) => line["qty"] = json!(line["qty"].as_u64().unwrap_or(0) + qty),
            None => lines.push(json!({ "slug": product.slug, "size": size, "qty": qty })),
        }
        r.set("shop.cart", Value::Array(lines));
        r.log(
            "cart",
            json!({ "add": product.slug, "size": size, "qty": qty }),
        );
    });
    html::see_other(&format!("{}/shop/cart", run.base()))
}

/// The remove-from-cart form.
#[derive(Debug, Deserialize)]
pub struct RemoveForm {
    line: usize,
}

async fn remove_from_cart(
    State(state): State<Shared>,
    Path(run): Path<String>,
    Form(form): Form<RemoveForm>,
) -> Response {
    let run = run_or_404!(run);
    state.runs.with(&run, |r| {
        let mut lines = r
            .get("shop.cart")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if form.line < lines.len() {
            let gone = lines.remove(form.line);
            r.log("cart", json!({ "remove": gone }));
        }
        r.set("shop.cart", Value::Array(lines));
    });
    html::see_other(&format!("{}/shop/cart", run.base()))
}

/// The checkout form.
#[derive(Debug, Deserialize)]
pub struct CheckoutForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    delivery: String,
}

/// An order line as the record shows it: `slug[/size][ xN]`.
pub fn line_key(line: &Value) -> String {
    let mut key = line["slug"].as_str().unwrap_or_default().to_owned();
    if let Some(size) = line["size"].as_str().filter(|s| !s.is_empty()) {
        key.push('/');
        key.push_str(size);
    }
    let qty = line["qty"].as_u64().unwrap_or(1);
    if qty > 1 {
        key.push_str(&format!(" x{qty}"));
    }
    key
}

async fn checkout(
    State(state): State<Shared>,
    Path(run): Path<String>,
    Form(form): Form<CheckoutForm>,
) -> Response {
    let run = run_or_404!(run);
    let lines = cart_lines(&state, &run);
    if lines.is_empty() || form.name.trim().is_empty() || form.address.trim().is_empty() {
        return html::see_other(&format!("{}/shop/cart?error=missing", run.base()));
    }
    let total: u64 = lines
        .iter()
        .filter_map(|l| {
            let product = catalog::by_slug(l["slug"].as_str()?)?;
            Some(u64::from(product.price_cents) * l["qty"].as_u64().unwrap_or(1))
        })
        .sum();
    let order = json!({
        "items": lines.iter().map(line_key).collect::<Vec<_>>(),
        "name": form.name.trim(),
        "address": form.address.trim(),
        "delivery": if form.delivery.is_empty() { "standard" } else { form.delivery.as_str() },
        "total_cents": total,
        "number": format!("SO-{}", run.code()),
    });
    state.runs.with(&run, |r| {
        r.set("shop.order", order.clone());
        r.push("shop.orders", order);
        r.set("shop.cart", json!([]));
        r.log("checkout", json!({}));
    });
    html::see_other(&format!("{}/shop/order", run.base()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_lines_name_size_and_quantity() {
        assert_eq!(
            line_key(&json!({ "slug": "mug-221", "size": "", "qty": 1 })),
            "mug-221"
        );
        assert_eq!(
            line_key(&json!({ "slug": "shirt-104", "size": "L", "qty": 2 })),
            "shirt-104/L x2"
        );
    }
}
