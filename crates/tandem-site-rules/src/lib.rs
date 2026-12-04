//! Site rules for agents: one line of plain text the human keeps for a site, which
//! every agent working there is told. See ADR 0051.
//!
//! [`SiteRuleStore`] owns `<profile>/site-rules.sqlite`. [`SitePattern`] reads a rule's
//! site, an exact host or `*.host` for it and every subdomain, and matches URLs to it.
//! Rules are guidance. Nothing here stops an agent. ADR 0037's approvals do that.

mod pattern;
mod store;

pub use pattern::SitePattern;
pub use store::{SCHEMA_VERSION, SiteRuleStore};

/// Errors from the site rules store.
#[derive(Debug, thiserror::Error)]
pub enum SiteRulesError {
    /// SQLite refused a statement or could not open the file.
    #[error("site rules database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The profile directory could not be created.
    #[error("site rules directory: {0}")]
    Io(#[from] std::io::Error),
    /// The site is not a host, or is a wildcard over a public suffix such as `*.com`.
    #[error(
        "{0} is not a site a rule can name. Use a host such as bank.example, or *.bank.example"
    )]
    BadSite(String),
    /// The rule is empty.
    #[error("a rule needs some text")]
    Empty,
    /// The rule is longer than [`tandem_core::site_rule::MAX_RULE_CHARS`].
    #[error("a rule holds at most {max} characters")]
    TooLong {
        /// The limit.
        max: usize,
    },
    /// The site already holds [`tandem_core::site_rule::MAX_RULES_PER_SITE`] rules.
    #[error("{site} already has {max} rules")]
    Full {
        /// The site.
        site: String,
        /// The limit.
        max: usize,
    },
    /// No rule has this ID.
    #[error("no rule {0}")]
    NotFound(i64),
}
