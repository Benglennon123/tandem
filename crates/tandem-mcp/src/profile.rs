//! Which tools a connection sees. `full` is every tool. `code` is `execute`, plus the
//! tools a script cannot stand in for.
//!
//! This is an experiment to measure the cost of the tool definitions an agent is sent
//! every turn. Once the benchmark decides, the losing profile goes. See
//! `docs/benchmarks.md`.

use rmcp::handler::server::router::tool::ToolRouter;

/// The environment variable that picks the profile for every connection: `code` or `full`.
pub const ENV: &str = "TANDEM_MCP_TOOLS";

/// The tools the code profile keeps. `screenshot` stays because a script gets the image
/// only as base64 text, which the model cannot see. The recipe tools stay because a script
/// cannot run or save a recipe, and they exist only when recipes are on.
pub const CODE_TOOLS: &[&str] = &[
    "execute",
    "screenshot",
    "list_recipes",
    "run_recipe",
    "save_recipe",
];

/// A set of tools to expose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToolProfile {
    /// Every tool. The default.
    #[default]
    Full,
    /// `execute` and [`CODE_TOOLS`].
    Code,
}

impl ToolProfile {
    /// The profile [`ENV`] names. Anything but `code` is [`ToolProfile::Full`]. Builds
    /// without `execute` always get the full profile.
    #[must_use]
    pub fn from_env() -> Self {
        Self::parse(std::env::var(ENV).ok().as_deref())
    }

    fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("code") if cfg!(feature = "code-mode") => Self::Code,
            _ => Self::Full,
        }
    }

    /// The profile's name, for logs.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Code => "code",
        }
    }

    /// `router` with only this profile's tools.
    pub(crate) fn apply<S>(self, mut router: ToolRouter<S>) -> ToolRouter<S>
    where
        S: Send + Sync + 'static,
    {
        if self == Self::Code {
            let drop: Vec<String> = router
                .list_all()
                .into_iter()
                .map(|t| t.name.to_string())
                .filter(|name| !CODE_TOOLS.contains(&name.as_str()))
                .collect();
            for name in drop {
                router.remove_route(&name);
            }
        }
        router
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_code_picks_the_code_profile() {
        assert_eq!(ToolProfile::parse(None), ToolProfile::Full);
        assert_eq!(ToolProfile::parse(Some("full")), ToolProfile::Full);
        assert_eq!(ToolProfile::parse(Some("bogus")), ToolProfile::Full);
        let code = if cfg!(feature = "code-mode") {
            ToolProfile::Code
        } else {
            ToolProfile::Full
        };
        assert_eq!(ToolProfile::parse(Some(" code ")), code);
    }
}
