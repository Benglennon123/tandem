//! `save_recipe`, `list_recipes` and `run_recipe`: keep a code mode run that worked and
//! run it again without the model. Built only with `code-mode`, and offered only while
//! recipes are on.

use std::time::{SystemTime, UNIX_EPOCH};

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData as McpError, tool, tool_router};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tandem_core::TabId;
use tandem_recipes::{Mode, Param, Recipe, RecipeStore, RecipesError, VERSION, lint, site};

use super::run::{Globals, run};
use super::tool::{render, site_rule_fields};
use crate::TandemServer;
use crate::server::json_result;

/// One input of a recipe, as `save_recipe` takes it.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub(crate) struct ParamArg {
    /// The name the script reads, as `params.<name>`.
    pub name: String,
    /// What to pass, such as "the customer's full name".
    #[serde(default)]
    pub description: String,
}

/// Arguments for `save_recipe`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub(crate) struct SaveArgs {
    /// A short slug, such as `ship-orders`. Saving a name again replaces that recipe.
    pub name: String,
    /// One line on what it does, for the human and for agents.
    pub description: String,
    /// The inputs. By default, the names of the `params` your last run had.
    #[serde(default)]
    pub params: Option<Vec<ParamArg>>,
    /// The script. By default, your last `execute` that returned without an error.
    #[serde(default)]
    pub code: Option<String>,
    /// A URL on the site it runs on. By default, the site of that run's tab.
    #[serde(default)]
    pub site: Option<String>,
}

/// Arguments for `list_recipes`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub(crate) struct ListArgs {
    /// Only this URL's site.
    #[serde(default)]
    pub url: Option<String>,
    /// Only the site of this tab's page.
    #[serde(default)]
    pub tab: Option<TabId>,
}

/// Arguments for `run_recipe`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub(crate) struct RunArgs {
    /// The recipe's name.
    pub name: String,
    /// Your tab, on the recipe's site. The script reads it as `tab`.
    pub tab: TabId,
    /// Its inputs, by name.
    #[serde(default)]
    pub params: Map<String, Value>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn bad(message: impl Into<String>) -> McpError {
    McpError::invalid_params(message.into(), None)
}

fn store_err(e: RecipesError) -> McpError {
    match e {
        RecipesError::Unknown { .. } | RecipesError::Refused(_) => bad(e.to_string()),
        RecipesError::Io { .. } | RecipesError::Parse { .. } => {
            McpError::internal_error(e.to_string(), None)
        }
    }
}

/// What `list_recipes` shows of one recipe.
fn summary(r: &Recipe) -> Value {
    json!({
        "name": r.name,
        "site": r.site,
        "description": r.description,
        "starts_at": r.starts_at,
        "params": r.params,
        "approved": r.is_approved(),
        "runs": r.stats.runs,
        "passed": r.stats.passed,
    })
}

impl TandemServer {
    fn store(&self) -> Result<&RecipeStore, McpError> {
        self.broker()
            .recipes()
            .map(AsRef::as_ref)
            .ok_or_else(|| bad("recipes are off"))
    }

    /// The site of `tab`'s page, if the tab is this agent's and on a site.
    fn site_of_tab(&self, tab: TabId) -> Result<String, McpError> {
        let info = self
            .broker()
            .tabs(self.agent())
            .into_iter()
            .find(|t| t.id == tab)
            .ok_or_else(|| bad(format!("{tab} is not one of your tabs")))?;
        info.url
            .as_ref()
            .and_then(|u| site::of(u.as_str()))
            .ok_or_else(|| bad("open a page on the recipe's site in the tab first"))
    }
}

#[tool_router(router = recipes_router, vis = "pub(crate)")]
impl TandemServer {
    #[tool(
        description = "Keep a task that worked as a recipe, so it can run again with new \
                       inputs without you. By default it keeps your last `execute` that \
                       returned without an error, with the names of its `params`. The \
                       script should work in `tab`, read its inputs from `params`, find \
                       targets with `tandem.locate`, not refs, and navigate by relative \
                       paths. It waits until the human approves it. It never keeps input \
                       values or anything typed into a password field."
    )]
    async fn save_recipe(
        &self,
        Parameters(args): Parameters<SaveArgs>,
    ) -> Result<CallToolResult, McpError> {
        let store = self.store()?;
        let proven = self.broker().proven(self.agent());
        let code = match (&args.code, &proven) {
            (Some(code), _) => code.clone(),
            (None, Some(p)) => p.code.clone(),
            (None, None) => {
                return Err(bad(
                    "nothing to save yet: run the task with execute first, or pass code",
                ));
            }
        };
        // The proving run counts only when it ran this script.
        let proven = proven.filter(|p| p.code == code);
        if let Some(field) = proven.as_ref().and_then(|p| p.typed_secret.as_ref()) {
            return Err(bad(format!(
                "the run typed into \"{field}\". Recipes never sign in: start the recipe after the sign-in"
            )));
        }
        if proven.as_ref().is_some_and(|p| p.ran_page_script) {
            return Err(bad(
                "the run used tandem.evaluate. Recipes cannot run page JavaScript: use the tandem actions",
            ));
        }
        let site = match (&args.site, &proven) {
            (Some(url), _) => {
                site::of(url).ok_or_else(|| bad(format!("{url} is not an http or https URL")))?
            }
            (None, Some(p)) => p
                .site
                .clone()
                .ok_or_else(|| bad("pass site: the run's tab was not on a site"))?,
            (None, None) => return Err(bad("pass site: the URL of a page the recipe runs on")),
        };
        let params: Vec<Param> = match args.params {
            Some(given) => given
                .into_iter()
                .map(|p| Param {
                    name: p.name,
                    description: p.description,
                })
                .collect(),
            None => proven
                .as_ref()
                .map(|p| &p.params)
                .into_iter()
                .flatten()
                .map(|name| Param {
                    name: name.clone(),
                    description: String::new(),
                })
                .collect(),
        };
        lint::check(&args.name, &params, &code).map_err(store_err)?;
        let recipe = Recipe {
            version: VERSION,
            name: args.name,
            site,
            description: args.description,
            starts_at: proven
                .as_ref()
                .and_then(|p| p.starts_at.clone())
                .unwrap_or_default(),
            params,
            code,
            targets: proven.map(|p| p.targets).unwrap_or_default(),
            saved_at: now(),
            approved: None,
            stats: tandem_recipes::Stats::default(),
        };
        let saved = store.save(recipe).map_err(store_err)?;
        tracing::info!(agent = %self.agent(), recipe = %saved.name, targets = saved.targets.len(), "recipe saved");
        json_result(&json!({
            "saved": saved.name,
            "site": saved.site,
            "targets": saved.targets.len(),
            "status": "waiting for the human to approve it",
        }))
    }

    #[tool(
        description = "List saved recipes: for a `url` or a `tab`'s site, or all. Each has \
                       its inputs, `starts_at`, the path it starts from, and whether the \
                       human approved it. Check here before a task on a site you have \
                       worked on."
    )]
    async fn list_recipes(
        &self,
        Parameters(args): Parameters<ListArgs>,
    ) -> Result<CallToolResult, McpError> {
        let store = self.store()?;
        let site = match (args.url, args.tab) {
            (Some(url), _) => Some(site::of(&url).ok_or_else(|| bad("not an http or https URL"))?),
            (None, Some(tab)) => Some(self.site_of_tab(tab)?),
            (None, None) => None,
        };
        let recipes = store.list(site.as_deref()).map_err(store_err)?;
        json_result(&recipes.iter().map(summary).collect::<Vec<_>>())
    }

    #[tool(
        description = "Run an approved recipe in your tab with these inputs. It runs the \
                       saved script, with no model, and returns what it returns. If the page \
                       changed and a target is gone, it stops and returns `stopped`: the \
                       call that failed, what it expected and what is there now. Then \
                       finish the task yourself from there."
    )]
    async fn run_recipe(
        &self,
        Parameters(args): Parameters<RunArgs>,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let store = self.store()?;
        let site = self.site_of_tab(args.tab)?;
        let recipe = store.get(&site, &args.name).map_err(store_err)?;
        if !recipe.is_approved() {
            return Err(bad(format!(
                "`{}` waits for the human to approve it",
                recipe.name
            )));
        }
        let problems = recipe.check_params(&args.params);
        if !problems.is_empty() {
            return Err(bad(problems.join(". ")));
        }
        let agent = self.agent();
        let mode = Mode::Replay {
            site: recipe.site.clone(),
            targets: recipe.targets.clone(),
        };
        let globals = Globals {
            params: Some(args.params),
            tab: Some(args.tab),
        };
        let before = super::approval::before(self.broker(), agent);
        let (outcome, trace, bytes, _) =
            run(self.broker(), agent, &recipe.code, globals, mode).await?;
        let calls = trace.calls();
        let stop = outcome.result.as_ref().err().cloned();
        tracing::info!(%agent, recipe = %recipe.name, calls, ok = stop.is_none(), "recipe run");
        if let Err(error) = store.record_run(&recipe.site, &recipe.name, stop.clone()) {
            tracing::warn!(%error, "could not count the recipe run");
        }
        let mut extra = Map::new();
        super::approval::wait(self.broker(), agent, &before, &context, &mut extra).await;
        extra.extend(site_rule_fields(self.broker(), agent));
        extra.insert("recipe".into(), json!(recipe.name));
        extra.insert("calls".into(), json!(calls));
        if let Some(stop) = stop {
            let page = self
                .broker()
                .tabs(agent)
                .into_iter()
                .find(|t| t.id == args.tab)
                .and_then(|t| t.url)
                .map(String::from);
            extra.insert(
                "stopped".into(),
                json!({
                    "after_calls": calls,
                    "error": stop,
                    "url": page,
                    "next": "The page differs from when it was saved. Finish the task \
                             yourself from here, then save_recipe again to replace it.",
                }),
            );
        }
        let result = render(outcome, extra);
        super::bytes::log(
            "run_recipe",
            agent,
            0,
            &bytes.attribute(&super::tool::text(&result)),
        );
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_are_listed() {
        let names: Vec<String> = TandemServer::recipes_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
        for want in ["save_recipe", "list_recipes", "run_recipe"] {
            assert!(names.iter().any(|n| n == want), "{want}");
        }
    }
}
