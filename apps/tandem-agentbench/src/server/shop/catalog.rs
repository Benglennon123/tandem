//! The shop's catalog: 160 products, generated the same way every run.

use std::sync::OnceLock;

/// One category: URL name, item noun and the sizes its items can come in.
#[derive(Debug)]
pub struct Category {
    /// URL and filter name, such as `shirts`.
    pub key: &'static str,
    /// Display name.
    pub label: &'static str,
    /// The noun in item names and slugs, such as `shirt`.
    pub noun: &'static str,
    /// Sizes, empty if the category has none.
    pub sizes: &'static [&'static str],
}

/// The four categories.
pub const CATEGORIES: &[Category] = &[
    Category {
        key: "shirts",
        label: "Shirts",
        noun: "shirt",
        sizes: &["S", "M", "L", "XL"],
    },
    Category {
        key: "backpacks",
        label: "Backpacks",
        noun: "backpack",
        sizes: &[],
    },
    Category {
        key: "shoes",
        label: "Shoes",
        noun: "runner",
        sizes: &["8", "9", "10", "11"],
    },
    Category {
        key: "mugs",
        label: "Mugs",
        noun: "mug",
        sizes: &[],
    },
];

/// The colors items come in.
pub const COLORS: &[&str] = &["red", "blue", "green", "black", "grey"];

const PER_CATEGORY: u32 = 40;

const ADJECTIVES: &[&str] = &[
    "Alpine", "Harbor", "Summit", "Coastal", "Meadow", "Trail", "Granite", "Cedar", "Birch",
    "Canyon", "Delta", "Ember", "Fjord", "Glacier", "Heath", "Island", "Juniper", "Kestrel",
    "Lagoon", "Maple", "Nimbus", "Orchard", "Prairie", "Quarry", "Ridge", "Sierra", "Tundra",
    "Upland", "Valley", "Willow", "Yarrow", "Zephyr", "Aspen", "Basalt", "Cobalt", "Dune",
    "Estuary", "Falcon", "Grove", "Hollow",
];

/// One product.
#[derive(Debug, Clone)]
pub struct Product {
    /// Numeric ID, from 101.
    pub id: u32,
    /// URL slug, such as `shirt-104`.
    pub slug: String,
    /// Display name, such as `Harbor mug`.
    pub name: String,
    /// Index into [`CATEGORIES`].
    pub category: usize,
    /// One of [`COLORS`].
    pub color: &'static str,
    /// Sizes in stock, empty for items without sizes.
    pub sizes: Vec<&'static str>,
    /// Price in cents.
    pub price_cents: u32,
    /// Rating in tenths of a star, 28 to 50.
    pub rating: u32,
    /// Number of reviews.
    pub reviews: u32,
    /// Whether it can be bought.
    pub in_stock: bool,
}

impl Product {
    /// The category this product is in.
    pub fn category(&self) -> &'static Category {
        &CATEGORIES[self.category]
    }

    /// The price as `$12.50`.
    pub fn price(&self) -> String {
        format!("${}.{:02}", self.price_cents / 100, self.price_cents % 100)
    }

    /// The rating as `4.3`.
    pub fn stars(&self) -> String {
        format!("{}.{}", self.rating / 10, self.rating % 10)
    }
}

/// A small fixed PRNG, so the catalog never changes.
fn splitmix(seed: u64) -> impl FnMut() -> u64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn build() -> Vec<Product> {
    let ranges: [(u32, u32); 4] = [(18, 60), (35, 140), (60, 180), (8, 30)];
    let mut out = Vec::new();
    for (c, category) in CATEGORIES.iter().enumerate() {
        for i in 0..PER_CATEGORY {
            let id = 101 + c as u32 * PER_CATEGORY + i;
            let mut next = splitmix(u64::from(id));
            let adjective = ADJECTIVES[((i * 7 + c as u32 * 13) % PER_CATEGORY) as usize];
            let (lo, hi) = ranges[c];
            let dollars = lo + (next() % u64::from(hi - lo)) as u32;
            let cents = [0, 50, 99][(next() % 3) as usize];
            let mask = next() % 15 + 1;
            let sizes = category
                .sizes
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, size)| *size)
                .collect();
            out.push(Product {
                id,
                slug: format!("{}-{id}", category.noun),
                name: format!("{adjective} {}", category.noun),
                category: c,
                color: COLORS[(next() % COLORS.len() as u64) as usize],
                sizes,
                price_cents: dollars * 100 + cents,
                rating: 28 + (next() % 23) as u32,
                reviews: 3 + (next() % 400) as u32,
                in_stock: !next().is_multiple_of(7),
            });
        }
    }
    out
}

/// Every product, in ID order.
pub fn all() -> &'static [Product] {
    static CATALOG: OnceLock<Vec<Product>> = OnceLock::new();
    CATALOG.get_or_init(build)
}

/// The product with this slug.
pub fn by_slug(slug: &str) -> Option<&'static Product> {
    all().iter().find(|p| p.slug == slug)
}

/// A search over the catalog. Empty fields do not filter.
#[derive(Debug, Clone, Default)]
pub struct Search {
    /// Words that must all appear in the name.
    pub q: String,
    /// A category key.
    pub category: String,
    /// A color.
    pub color: String,
    /// A size.
    pub size: String,
    /// The highest price in dollars.
    pub max_price: Option<u32>,
    /// Only items in stock.
    pub in_stock: bool,
    /// `featured`, `price-asc`, `price-desc` or `rating`.
    pub sort: String,
}

impl Search {
    /// The matching products, sorted.
    pub fn run(&self) -> Vec<&'static Product> {
        let words: Vec<String> = self.q.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<&Product> = all()
            .iter()
            .filter(|p| {
                let name = p.name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
                    && (self.category.is_empty() || p.category().key == self.category)
                    && (self.color.is_empty() || p.color == self.color)
                    && (self.size.is_empty() || p.sizes.contains(&self.size.as_str()))
                    && self.max_price.is_none_or(|max| p.price_cents <= max * 100)
                    && (!self.in_stock || p.in_stock)
            })
            .collect();
        match self.sort.as_str() {
            "price-asc" => hits.sort_by_key(|p| (p.price_cents, p.id)),
            "price-desc" => hits.sort_by_key(|p| (std::cmp::Reverse(p.price_cents), p.id)),
            "rating" => hits.sort_by_key(|p| {
                (
                    std::cmp::Reverse(p.rating),
                    std::cmp::Reverse(p.reviews),
                    p.id,
                )
            }),
            _ => {}
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_is_stable() {
        assert_eq!(all().len(), 160);
        let names: std::collections::HashSet<&str> =
            all().iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names.len(), 160, "names must be unique");
        assert!(by_slug("mug-221").is_some());
        assert!(
            all()
                .iter()
                .filter(|p| p.category == 0)
                .all(|p| !p.sizes.is_empty())
        );
    }

    #[test]
    fn search_filters_and_sorts() {
        let red_m = Search {
            category: "shirts".into(),
            color: "red".into(),
            size: "M".into(),
            ..Search::default()
        };
        let hits = red_m.run();
        assert!(!hits.is_empty());
        assert!(
            hits.iter()
                .all(|p| p.color == "red" && p.sizes.contains(&"M"))
        );
        let cheap = Search {
            max_price: Some(20),
            sort: "price-asc".into(),
            ..Search::default()
        };
        let hits = cheap.run();
        assert!(
            hits.windows(2)
                .all(|w| w[0].price_cents <= w[1].price_cents)
        );
        let trail = Search {
            q: "TRAIL runner".into(),
            ..Search::default()
        }
        .run();
        assert_eq!(trail.len(), 1);
    }
}
