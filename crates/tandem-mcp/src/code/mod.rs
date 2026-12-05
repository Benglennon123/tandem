//! Code mode: the `execute` tool, where an agent sends JavaScript instead of one tool
//! call per step.
//!
//! The code runs in a fresh V8 isolate from `tandem-codemode`. `api.js` installs the
//! `tandem` object, `api.d.ts` declares it for the tool description, and [`api`] maps
//! each call onto the broker as the calling agent. Only the returned value and the
//! console lines go back to the agent.
//!
//! The tool exists only with the `code-mode` feature, which needs V8. The API mapping is
//! plain Rust and is tested without it.
//!
//! With recipes on, a run that worked can be kept and run again with new inputs, in
//! [`recipes`]. Both kinds of run go through `run`.

pub mod api;
#[cfg_attr(not(feature = "code-mode"), allow(dead_code))]
mod bytes;
pub mod comments;
#[cfg_attr(not(feature = "code-mode"), allow(dead_code))]
mod fields;
#[cfg_attr(not(feature = "code-mode"), allow(dead_code))]
mod progress;
#[cfg(feature = "code-mode")]
pub(crate) mod recipes;
#[cfg(feature = "code-mode")]
pub(crate) mod run;
pub mod tailors;
pub mod target;
#[cfg(feature = "code-mode")]
pub(crate) mod tool;

/// TypeScript declarations of the `tandem` object, as the agent sees them.
pub const DECLARATIONS: &str = include_str!("api.d.ts");

/// TypeScript declarations of the tailor methods, shown only while tailors are on. They
/// go in the `code` argument's description, since the tool's own is full. See ADR 0046.
pub const TAILOR_DECLARATIONS: &str = include_str!("tailors.d.ts");

/// TypeScript declarations of the comment methods, shown only while comments are on,
/// for the same reason. See ADR 0058.
pub const COMMENT_DECLARATIONS: &str = include_str!("comments.d.ts");

/// The JavaScript that installs the `tandem` object in the sandbox.
pub const BINDINGS: &str = include_str!("api.js");

/// Most bytes of returned JSON sent back to the agent.
pub const MAX_RESULT_BYTES: usize = 64 * 1024;
