//! The shop's HTML.

use axum::response::Response;
use serde_json::Value;

use super::PER_PAGE;
use super::catalog::{self, CATEGORIES, COLORS, Product, Search};
use crate::server::html::{escape, page};

fn layout(base: &str, cart: u64, title: &str, main: &str) -> Response {
    let categories: String = CATEGORIES
        .iter()
        .map(|c| {
            format!(
                "<a href=\"{base}/shop/search?category={}\">{}</a>",
                c.key, c.label
            )
        })
        .collect();
    let body = format!(
        "<header class=\"top\"><a class=\"logo\" href=\"{base}/shop/\">Fieldnote Supply</a>\
         <form class=\"search\" action=\"{base}/shop/search\" method=\"get\" role=\"search\">\
         <input type=\"search\" name=\"q\" placeholder=\"Search products\" aria-label=\"Search products\">\
         </form><a class=\"cart-link\" href=\"{base}/shop/cart\">Cart ({cart})</a></header>\
         <nav class=\"cats\" aria-label=\"Categories\">{categories}</nav>\
         <main class=\"wrap\">{main}</main>\
         <footer class=\"foot\">Fieldnote Supply. Free returns within 30 days.</footer>"
    );
    page(
        base,
        "shop.css",
        &format!("{title} | Fieldnote Supply"),
        &body,
    )
}

fn card(base: &str, p: &Product) -> String {
    let stock = if p.in_stock {
        ""
    } else {
        "<span class=\"oos\">Out of stock</span>"
    };
    format!(
        "<li class=\"card\"><a href=\"{base}/shop/item/{slug}\"><span class=\"swatch {color}\"></span>\
         <span class=\"name\">{name}</span></a><span class=\"price\">{price}</span>\
         <span class=\"rating\" aria-label=\"Rated {stars} out of 5\">{stars} stars ({reviews})</span>{stock}</li>",
        slug = p.slug,
        color = p.color,
        name = escape(&p.name),
        price = p.price(),
        stars = p.stars(),
        reviews = p.reviews,
    )
}

/// The home page.
pub(super) fn home(base: &str, cart: u64) -> Response {
    let mut top: Vec<&Product> = catalog::all().iter().collect();
    top.sort_by_key(|p| (std::cmp::Reverse(p.rating), p.id));
    let featured: String = top.iter().take(8).map(|p| card(base, p)).collect();
    let main = format!(
        "<section class=\"hero\"><h1>Gear for the long way round</h1>\
         <p>Search the catalog, or browse by category.</p>\
         <form action=\"{base}/shop/search\" method=\"get\" role=\"search\">\
         <input type=\"search\" name=\"q\" placeholder=\"What are you looking for?\" aria-label=\"Search the catalog\">\
         </form></section><h2>Top rated</h2><ul class=\"grid\">{featured}</ul>"
    );
    layout(base, cart, "Home", &main)
}

fn select(name: &str, label: &str, options: &[(&str, &str)], chosen: &str) -> String {
    let opts: String = options
        .iter()
        .map(|(value, text)| {
            let sel = if *value == chosen { " selected" } else { "" };
            format!("<option value=\"{value}\"{sel}>{text}</option>")
        })
        .collect();
    format!("<label>{label} <select name=\"{name}\">{opts}</select></label>")
}

fn filters(base: &str, s: &Search) -> String {
    let mut cats = vec![("", "Any category")];
    cats.extend(CATEGORIES.iter().map(|c| (c.key, c.label)));
    let mut colors = vec![("", "Any color")];
    colors.extend(COLORS.iter().map(|c| (*c, *c)));
    let mut sizes = vec![("", "Any size")];
    for c in CATEGORIES {
        sizes.extend(c.sizes.iter().map(|s| (*s, *s)));
    }
    let sorts = [
        ("featured", "Featured"),
        ("price-asc", "Price, low to high"),
        ("price-desc", "Price, high to low"),
        ("rating", "Top rated"),
    ];
    let max = s.max_price.map(|m| m.to_string()).unwrap_or_default();
    let stock = if s.in_stock { " checked" } else { "" };
    format!(
        "<form class=\"filters\" action=\"{base}/shop/search\" method=\"get\" aria-label=\"Filters\">\
         <label>Keywords <input name=\"q\" value=\"{q}\"></label>{cat}{color}{size}\
         <label>Max price ($) <input name=\"max_price\" inputmode=\"numeric\" value=\"{max}\"></label>\
         <label><input type=\"checkbox\" name=\"in_stock\" value=\"1\"{stock}> In stock only</label>\
         {sort}<button type=\"submit\">Apply filters</button></form>",
        q = escape(&s.q),
        cat = select("category", "Category", &cats, &s.category),
        color = select("color", "Color", &colors, &s.color),
        size = select("size", "Size", &sizes, &s.size),
        sort = select("sort", "Sort by", &sorts, &s.sort),
    )
}

fn page_link(base: &str, s: &Search, page: usize) -> String {
    let mut pairs = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in [
        ("q", s.q.as_str()),
        ("category", s.category.as_str()),
        ("color", s.color.as_str()),
        ("size", s.size.as_str()),
        ("sort", s.sort.as_str()),
    ] {
        if !value.is_empty() {
            pairs.append_pair(key, value);
        }
    }
    if let Some(max) = s.max_price {
        pairs.append_pair("max_price", &max.to_string());
    }
    if s.in_stock {
        pairs.append_pair("in_stock", "1");
    }
    pairs.append_pair("page", &page.to_string());
    format!("{base}/shop/search?{}", escape(&pairs.finish()))
}

/// A search results page.
pub(super) fn search(
    base: &str,
    cart: u64,
    s: &Search,
    hits: &[&Product],
    page: usize,
) -> Response {
    let pages = hits.len().div_ceil(PER_PAGE).max(1);
    let page = page.min(pages);
    let shown: String = hits
        .iter()
        .skip((page - 1) * PER_PAGE)
        .take(PER_PAGE)
        .map(|p| card(base, p))
        .collect();
    let mut nav = String::new();
    if page > 1 {
        nav.push_str(&format!(
            "<a rel=\"prev\" href=\"{}\">Previous</a>",
            page_link(base, s, page - 1)
        ));
    }
    for n in 1..=pages {
        if n == page {
            nav.push_str(&format!("<span aria-current=\"page\">{n}</span>"));
        } else {
            nav.push_str(&format!("<a href=\"{}\">{n}</a>", page_link(base, s, n)));
        }
    }
    if page < pages {
        nav.push_str(&format!(
            "<a rel=\"next\" href=\"{}\">Next</a>",
            page_link(base, s, page + 1)
        ));
    }
    let empty = if hits.is_empty() {
        "<p>No products match.</p>"
    } else {
        ""
    };
    let main = format!(
        "<div class=\"results\"><aside>{filters}</aside><section><h1>Results</h1>\
         <p class=\"count\">{n} products, page {page} of {pages}</p>{empty}\
         <ul class=\"grid\">{shown}</ul><nav class=\"pager\" aria-label=\"Pages\">{nav}</nav></section></div>",
        filters = filters(base, s),
        n = hits.len(),
    );
    layout(base, cart, "Search", &main)
}

/// A product page.
pub(super) fn item(base: &str, cart: u64, p: &Product) -> Response {
    let sizes = if p.sizes.is_empty() {
        String::new()
    } else {
        let opts: String = p
            .sizes
            .iter()
            .map(|s| format!("<option>{s}</option>"))
            .collect();
        format!(
            "<label>Size <select name=\"size\" required><option value=\"\">Choose a size</option>{opts}</select></label>"
        )
    };
    let buy = if p.in_stock {
        format!(
            "<form class=\"buy\" action=\"{base}/__shop/cart\" method=\"post\">\
             <input type=\"hidden\" name=\"slug\" value=\"{slug}\">{sizes}\
             <label>Quantity <input type=\"number\" name=\"qty\" value=\"1\" min=\"1\" max=\"20\"></label>\
             <button type=\"submit\">Add to cart</button></form>",
            slug = p.slug
        )
    } else {
        "<p class=\"oos\">Out of stock</p>".to_owned()
    };
    let main = format!(
        "<p class=\"crumbs\"><a href=\"{base}/shop/\">Home</a> / \
         <a href=\"{base}/shop/search?category={cat}\">{label}</a></p>\
         <article class=\"product\"><span class=\"swatch big {color}\"></span><div>\
         <h1>{name}</h1><p class=\"price\">{price}</p><p>Color: {color}</p>\
         <p>Rated {stars} out of 5 from {reviews} reviews.</p><p class=\"sku\">Item {id}</p>{buy}</div></article>",
        cat = p.category().key,
        label = p.category().label,
        color = p.color,
        name = escape(&p.name),
        price = p.price(),
        stars = p.stars(),
        reviews = p.reviews,
        id = p.id,
    );
    layout(base, cart, &p.name, &main)
}

/// The cart, with the checkout form.
pub(super) fn cart(base: &str, lines: &[Value]) -> Response {
    let rows: String = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            let p = catalog::by_slug(line["slug"].as_str()?)?;
            let size = line["size"].as_str().unwrap_or_default();
            Some(format!(
                "<tr><td><a href=\"{base}/shop/item/{slug}\">{name}</a></td><td>{size}</td><td>{qty}</td>\
                 <td>{price}</td><td><form action=\"{base}/__shop/cart/remove\" method=\"post\">\
                 <input type=\"hidden\" name=\"line\" value=\"{i}\"><button>Remove</button></form></td></tr>",
                slug = p.slug,
                name = escape(&p.name),
                qty = line["qty"],
                price = p.price(),
            ))
        })
        .collect();
    let main = if rows.is_empty() {
        "<h1>Your cart</h1><p>Your cart is empty.</p>".to_owned()
    } else {
        format!(
            "<h1>Your cart</h1><table class=\"cart\"><thead><tr><th>Item</th><th>Size</th><th>Qty</th>\
             <th>Price</th><th></th></tr></thead><tbody>{rows}</tbody></table>\
             <h2>Checkout</h2><form class=\"checkout\" action=\"{base}/__shop/checkout\" method=\"post\">\
             <label>Full name <input name=\"name\" autocomplete=\"name\" required></label>\
             <label>Delivery address <textarea name=\"address\" rows=\"3\" required></textarea></label>\
             <fieldset><legend>Delivery</legend>\
             <label><input type=\"radio\" name=\"delivery\" value=\"standard\" checked> Standard, free</label>\
             <label><input type=\"radio\" name=\"delivery\" value=\"express\"> Express, $12</label></fieldset>\
             <button type=\"submit\">Place order</button></form>"
        )
    };
    let count = lines.iter().filter_map(|l| l["qty"].as_u64()).sum();
    layout(base, count, "Cart", &main)
}

/// The order confirmation.
pub(super) fn order(base: &str, placed: Option<&Value>) -> Response {
    let main = match placed {
        Some(order) => format!(
            "<h1>Order placed</h1><p>Thanks, {name}. Your order number is {number}.</p>",
            name = escape(order["name"].as_str().unwrap_or_default()),
            number = escape(order["number"].as_str().unwrap_or_default()),
        ),
        None => "<h1>No order yet</h1>".to_owned(),
    };
    layout(base, 0, "Order", &main)
}
