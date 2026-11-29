# 0029. Recipes replay a task without the model

- Status: proposed
- Date: 2026-11-29

Builds on [0022](0022-code-mode-next-to-mcp-tools.md) and [0027](0027-agent-actions-and-snapshots-on-chromium.md).

## Context

Most browser work repeats. The same form each week, the same bulk change on the same admin page, the same quote with other numbers. Every harness today pays the model for every repeat: it reads the page again, finds the same buttons again and makes the same choices again. A repeat costs as much as the first run and fails as often.

tandem already has most of what a replay needs:

- Code mode (`execute`) runs a whole task as one script. A script that worked is a precise record of what worked.
- Snapshots come from Chromium's accessibility tree, so every target has a role and a name, and sits inside named rows, groups, forms and dialogs.
- The broker already rebinds a stale ref when exactly one node has its role and name.

What is missing is a way to keep a script that worked, give it inputs, find its targets again on a page that is not the same page, and stop cleanly when the page has changed beyond that.

Raw refs cannot be replayed. A ref is tied to one node for that node's life, and a new page load makes new nodes.

## Decision

A recipe is a code mode script that worked once, kept per site, with named inputs. Running it costs one tool call and no model reasoning. If a target is gone, it stops and hands back to the model with what it expected and what is there now.

### What a recipe stores

| Field | What it is |
| --- | --- |
| `name` | A short slug, unique per site, such as `mark-orders-shipped` |
| `site` | The origin it runs on, such as `https://admin.example.com` |
| `description` | One line the human and the agent read |
| `starts_at` | The path the proving run started on, so a caller knows where to begin |
| `params` | Names and descriptions of the inputs. Never their values |
| `code` | The script. It reads its inputs from `params` and its tab from `tab` |
| `targets` | Each target the proving run found, as its locator and the outline line it matched |
| `approved` | The fingerprint of what the human approved, or nothing |
| `stats` | Runs, passes and why the last run stopped |

Recipes live in the profile, one JSON file each, in `<profile>/recipes/`. A small new crate, `tandem-recipes`, owns the format, the store, target matching and the save checks. It is plain data with no async and no engine. `tandem-settings` is the wrong home: settings are the human's choices, while recipes are records that grow, like history.

A recipe never stores secrets:

- Input values are never saved, only their names. They come with each run.
- An input whose name looks like a secret (password, passcode, PIN, one-time code, token, card number, security code) is refused at save.
- If the proving run typed into a field whose name looks like a secret, the save is refused. The error says to start the recipe after the sign-in. Signing in stays with the human, who has the shared cookie jar for it.
- While a recipe runs, typing into such a field is refused, whatever the script says.

### How a recipe is matched to a site

By origin: scheme, host and port. `run_recipe` refuses a tab whose page is on another origin, and a recipe's `navigate` may not leave its origin. A subdomain is another site. `list_recipes` takes a URL or a tab and lists that origin's recipes.

Paths are not part of the match. They often hold IDs that change, as the benchmark's run IDs do. `starts_at` is a hint, not a rule. Inside a recipe, `navigate` takes paths relative to the current page, such as `./page-2.html` or `../orders/`, so a script never bakes in an ID it happened to see.

### How steps find their targets again

A new code mode call, `tandem.locate(tab, { role, name, near })`, finds one node by what it is, not by its ref:

1. It reads the page's outline, the same nodes `snapshot` returns.
2. It keeps nodes with that `role`, then those whose name equals `name`, ignoring case and spacing. If none does, it accepts a name that contains it, but only if exactly one does, so lookalike names such as "Kofi Mensa" next to "Kofi Mensah" never pass for each other.
3. `near` is surrounding text: the name of a row, group, form, dialog, list item or landmark around the node, or the nearest heading before it. It picks one of several equal matches, such as the Save button in the row for order 4014.
4. Exactly one match returns the node with a fresh ref. None or several throws, naming the locator, the line the proving run matched, and up to five candidates now on the page.

`find` stays for filtering inside a snapshot. `locate` is what recipes use to act. A recipe's script must not hold ref literals such as `'e123'`. Save refuses them and says to use `locate`.

Inputs flow through plain JavaScript, so a locator can use one: ``tandem.locate(tab, { role: 'combobox', name: `Status for order ${id}` })``.

### The MCP surface

| Tool | Arguments | What it does |
| --- | --- | --- |
| `execute` | `code, params?` | As before. `params` is a JSON object the code reads as `params` |
| `save_recipe` | `name, description, params?, code?, site?` | Keeps the connection's last successful `execute` as a recipe, waiting for the human. `code` replaces the script, `params` describes the inputs |
| `list_recipes` | `url?` or `tab?` | The site's recipes, with their inputs, `starts_at`, whether they are approved, and their runs |
| `run_recipe` | `name, tab, params` | Runs an approved recipe in the agent's tab. Returns what the script returns, or where it stopped |

A save defaults to the last `execute` that returned without an error, so the agent does not send the script twice. Saving a recipe under a name it already has replaces it and clears its approval.

A stopped run returns `stopped`, with the call that failed, its error, the page's URL and title, and how many calls ran before it. The agent then finishes by hand from where the recipe stopped, and can save a new version.

The tools exist only with code mode and while recipes are on. A plain tool-by-tool run cannot be saved yet. Turning a tool call trace into a script is a follow-up.

### Safety

- **Nothing runs unapproved.** A saved recipe waits. `run_recipe` refuses it until the human approves it. Approval stores a fingerprint of the site, script and inputs, so a recipe changed after approval waits again.
- **The human sees what they approve.** A recipes pane in Settings lists them by site. Each shows its description, its inputs and its steps in mono, with the targets the proving run found, then Approve and Delete. A recipe running in a tab shows in that tab's pill as agent activity, in the accent, like any agent action.
- **Recipes never run on their own.** There are no triggers, schedules or background runs. A run is always one explicit call, from an agent or from the human, in a tab the caller holds. Ownership and control apply as for any action, so a human takeover pauses a recipe mid-run.
- **A recipe stays in its tab and on its site.** It cannot list, take or release the human's tabs, and cannot navigate to another origin. Popups its page opens are its own tabs, as for any agent action.
- **Limits.** A run has code mode's limits: 60 s, 128 MB of heap, 64 KB of result.

The approval fingerprint guards against honest mistakes, not attackers. Anything that can write the profile can already change settings and cookies.

### How the benchmark measures it

`just agentbench --replay` runs each task twice per attempt, on one profile:

1. **First run.** The task as usual, with recipes on. The prompt adds one line: run a recipe if one fits, else do the task with `execute` and save it as a recipe.
2. **The human approves.** The runner plays the human and approves every saved recipe, as the chrome would.
3. **Replay run.** A fresh run on the same profile, with the same added line. A task with a `[replay]` table uses its goal and checks, with new inputs, so a recipe that only works for one set of values fails.

Results gain `phase` (`first` or `replay`) and whether a recipe ran, and the summary reports tokens and pass rate for each phase. The replay should pass as often as the first run for a small fraction of its tokens. A replay that stops and hands back counts as a pass only if the agent then finishes the task.

### Prototype

Behind `TANDEM_RECIPES=1`, read at launch. Without it, nothing changes: no tools, no store. Approval goes through the profile with `tandem-mcp recipes approve <url> <name>` until the Settings pane is built. The benchmark approves through the same store.

## Consequences

- A repeat of a known task costs about one tool call. A conventional harness cannot do this, since it has neither a script that worked nor a stable way to find its targets again.
- Recipes run without the model's judgement. A page that changed in a way `locate` cannot see, such as a button that kept its name but changed its meaning, can make a recipe do the wrong thing. Approval, staying on one origin, and stopping at the first missing target limit this, but cannot rule it out.
- The agent decides what to keep, through `save_recipe`. A clumsy script makes a clumsy recipe. The human's review is the check.
- Recipes need code mode. Agents that never use `execute` get nothing until tool call traces can be turned into scripts.
- Sign-ins stay out of recipes, so a recipe on a site that signs out often stops at once and hands back. That is the price of storing no secrets.
- `locate` helps plain code mode runs too, since a script that finds its targets by role, name and context survives page loads.
