# 0055. One list of flags

- Status: proposed
- Date: 2026-12-04

## Context

tandem has about 50 `TANDEM_*` variables. [Flags](../flags.md) lists them all. Seven gate product features, five are test switches, eight are dev hooks, and the rest are paths and build inputs.

Each crate reads its own variable, so:

- There is no one place that says what a flag gates, its default, or when it goes away. Adding a flag means reading code to see how the last one was done.
- Values differ. `TANDEM_EXTENSIONS=true` does nothing, while `TANDEM_RECIPES=true` turns recipes on.
- A shipped release honours every switch. `tandem-mcp` passes on every `TANDEM_*` variable it has when it starts the app. So whatever wrote an agent's environment can start the human's tandem with `TANDEM_APPROVALS=off`, or with `TANDEM_CHROMIUM_SWITCHES=--remote-debugging-port=9222`. Both act on the human's own profile and sign-ins.
- A feature can only be tried from a terminal. A colleague on the trial cannot turn on web panels.
- Nothing says how a flag ends. "One clear way" means a feature that ships loses its flag and its off path, but nothing prompts it.

Every test launcher already uses a temp profile and CEF cache: `launch-test.sh`, `visual-check.sh`, `media-test.sh`, `ahead-test.sh`, `agent-check.py`, the bench runner and `membench`. The human's everyday tandem never sets either.

## Decision

### One registry

`tandem_core::flags` lists every variable the app reads at run time, as plain data. Each entry has its name, its kind, its default, its ADR, and the one line `docs/flags.md` shows. The kinds:

| Kind | What it is | Release build |
| --- | --- | --- |
| `Product` | A feature waiting to ship, such as `TANDEM_LOAD_AHEAD` | Honoured |
| `Test` | Changes behaviour for a run, such as `TANDEM_APPROVALS` and `TANDEM_CHROMIUM_SWITCHES` | Only on an isolated launch |
| `Hook` | Measures or drives a run, such as `TANDEM_PROBE_DIR` and `TANDEM_TYPE_SCRIPT` | Only on an isolated launch |
| `Path` | `TANDEM_PROFILE`, `TANDEM_CEF_CACHE`, `TANDEM_SOCKET` | Honoured |

It lives in `tandem-core` because every crate with a flag needs it, and it is plain data. `tandem-core/src/paths.rs` already reads the environment, so reading it here adds no new kind of dependency.

One parser serves every on-off flag: `1` turns it on, `0` turns it off, anything else is read as unset and named in a warning at launch. Words such as `true` and `off` are not accepted, so there is one way to write a flag. Crates keep their own `enabled()` functions, which call the registry, so no caller changes.

The registry lists build, release and dev script variables too, as their own kinds, so it names every `TANDEM_*` variable in the repo. It is the source of truth, and its tests hold everything else to it:

- Every `TANDEM_*` word in `apps/`, `crates/`, `bench/runner/`, `scripts/` and the justfile must be in the registry.
- Every registry entry must still be named somewhere there, so a flag whose code is deleted must leave the list.
- Every entry's `read_in` file must name it, and every ADR it links must exist.
- The tables in `docs/flags.md`, between its `flags:start` and `flags:end` markers, must match the registry. `just flags-doc` writes them. The prose around them stays hand written.

A markdown file alone drifts, since nothing checks it. Generating the whole doc would lose the prose on blockers and history. So the list is code and the tables are written from it.

### Test switches need an isolated launch

A `Test` or `Hook` variable takes effect only when `TANDEM_PROFILE` and `TANDEM_CEF_CACHE` are both set. Otherwise the app logs a warning naming it and ignores it. Chromium's cookies live in the CEF cache, so both must move away from the human's.

This keeps every test run working with no change, in dev builds and the signed build alike. It closes the route to the human's own profile, whoever sets the variable. A caller that sets both gets a fresh profile with no sign-ins, which is worth nothing to an attacker.

`tandem-mcp` passes on only the variables in the registry, not every `TANDEM_*` one.

### Labs for flags ready to try

A product flag ready for people outside to try moves to Labs. `tandem-settings` gets a `labs` section with one switch per Labs flag, off by default. Settings gets a Labs pane that lists them, each with one line on what it does and that it may change. A change applies at the next launch.

The environment still wins over the settings file, so test runs stay repeatable.

A flag starts as `Product` without a Labs switch, as all seven are today. It moves to Labs when its ADR's blockers for trying it are done. Load ahead, once its guard rails land, and web panels are the first candidates.

### How a flag ends

A flag ends in one pull request, one of two ways:

- **Ships.** The feature is on for everyone. Delete the registry entry, the variable, the Labs switch, the code path for off, and any test of the off path. Set the ADR to accepted. Move the row in `docs/flags.md` to a removed table with the version. A settings switch the human keeps, such as ad blocking, is a new setting, not the old flag.
- **Dropped.** Delete the feature's code with the flag. Mark the ADR superseded or rejected.

Each release, the release checklist asks of every `Product` flag: ship, move to Labs, keep, or drop. Recipes stay a deliberate prototype, so the answer there is keep.

Flipping a flag's default without deleting it is not a step. A feature on by default keeps no off switch, apart from a setting the human asked for.

### Release configuration

- `scripts/release/release.env` holds the non-secret release inputs: `TANDEM_SITE_URL`, `TANDEM_SIGN_IDENTITY`, `TANDEM_NOTARY_PROFILE`, `TANDEM_RELEASES_REPO` and `TANDEM_TELEMETRY_HOST`. `release-macos.sh` sources it, and the shell's exports override it. The release no longer depends on one `~/.zshrc`.
- A real release, not `--try` or `--unsigned`, fails without `TANDEM_TELEMETRY_KEY`. Today it only warns.

### Order

Each step is its own pull request, and none changes a flag's default.

1. The registry, the one parser, the source checks and the written tables. Built with this record.
2. The isolated launch rule, and `tandem-mcp` passing on registry variables only.
3. `release.env` and the telemetry check.
4. The Labs section and pane, with the first flag ready for it. It needs `docs/brand.md` for the pane.

Steps 1 and 2 matter most. Step 2 should land before the first public release.

## Consequences

- One place to read what is gated, and one shape for a new flag.
- Every on-off flag takes `1` or `0`. `TANDEM_RECIPES=true`, which worked, now logs a warning and does nothing. Test runs write `TANDEM_APPROVALS=0` instead of `off`. No default changes.
- A run that sets a test switch without a temp profile and cache stops working, with a warning. No launcher does that today. A human trying `TANDEM_CHROMIUM_SWITCHES` on their own profile has to set both paths.
- Agents lose a way to turn off approvals on the human's tandem.
- Labs adds a pane to Settings and a section to `settings.json`, and some features meet people sooner.
- Ending a flag is written down, so off paths stop piling up.
- Out of scope: the mock keychain in releases. It needs its own decision, since moving off it needs a cookie migration. See [flags](../flags.md#not-ready-yet).
