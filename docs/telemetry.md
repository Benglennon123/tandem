# Telemetry

tandem can tell us how it is used and how it fails, so we can make it better. This page lists everything it can send. The code is `crates/tandem-telemetry`, and `Event` in `src/event.rs` is the same list in Rust. Keep the two in step.

## The rules

- Nothing personal leaves your Mac. No URL, page title, search, typed text, file path, cookie, password or page content is ever part of an event. Feedback you write and send yourself is separate. See [Feedback](#feedback).
- Two switches, both in Settings, Privacy: usage, and crash reports. Each applies at once.
- `DO_NOT_TRACK=1` or `TANDEM_TELEMETRY=off` in the environment turns both off, whatever Settings say.
- Turning both off forgets the install ID. Turning them back on starts as a new install, not linked to the old one.
- Every event is written to `<profile>/telemetry/sent.jsonl` as well, so you can read exactly what was sent. Settings, Privacy, "Show what was sent" opens it in Finder. The log is kept under 1 MB.
- Only a release build made with `TANDEM_TELEMETRY_KEY` sends anything. A debug build, or a build from source without the key, writes the log and sends nothing. A fork never reports to us by accident.
- Every event says which kind of build sent it, in `channel`: `release` for a build `just release` made for people to use, `dev` for any other. The dashboard counts `release` only, so our own builds never mix with the numbers from people trying tandem.
- Every event also says whose install it is, in `install_kind`: `person`, `maker` or `automation`. The dashboard counts `person` only, so the maker's own Macs, test runs and CI runners never pass for people. See [People, not installs](#people-not-installs).
- Strings are names from closed lists, or names the code chose, such as a command's. A test, `every_string_an_event_sends_is_on_the_allowlist` in `src/event/allowlist.rs`, builds one of every event and fails on any string property not on its list. Another fails if an event has no row on this page.

Both switches are on by default. The first step of the welcome says so and shows both switches, so either can be turned off before anything else. Settings, Privacy has them too.

## The questions it answers

Events are there to answer these questions, and no others. The [dashboard](#dashboard) has a saved insight for each.

1. **Who stays.** Whether new people get through the welcome and where they leave it, with `welcome_step`. Daily and weekly active installs, days used per week, session length, whether tandem is the default browser, which browser they came from, and retention by week since install. `app_started`, `app_quit`, `resources_sampled` (every 15 minutes while open, so a session's length is its first to last event), `usage_daily` (`default_browser`, `imported_from`), `import_finished`, and `install_week` on every event.
2. **What gets used.** For each human feature, how often and by how many installs, and whether by keyboard or pointer. `command_used` (with `via`), `feature_used`, `tab_menu_used`, `command_bar_picked`, `setting_changed`, `tailor_saved`, `import_finished`, and `usage_daily` for what a profile keeps: spaces, Essentials, pinned tabs, folders, web panels, tailors, site rules, blocking, auto-archive and tab unloading. "Used once and never again" is an install with one day of a feature's events and none after, which the cut list insight shows.
3. **The agent loop.** Connecting an agent app from inside tandem and what stops it, agent sessions a day, by client, `execute` runs and how they end, signed in or not, the API calls scripts make, hand-offs to the human and how long they wait, and takeovers. `agent_setup`, `agent_connected`, `agent_tool_called`, `agent_script_ran`, `human_request_resolved`, `control_changed`.
4. **What hurts.** Hangs and how they end, crashes, failed loads by kind, things sites want that tandem lacks, reopening a tab just closed, quitting soon after launch, and slow launches. `page_unresponsive`, `page_crashed`, `$exception`, `page_load_failed`, `missing_feature`, `tab_reopened`, `app_quit`, `app_launched`.
5. **Performance as felt.** Launch time, input lag, hangs and where they sat, INP, where page load time went, and memory, as summaries, how much disk tandem takes, and how often loading ahead and the caches spare a wait. `app_launched`, `responsiveness_sampled`, `resources_sampled`, `page_loads`, `load_phases`, `pages_served`, `tab_reloads`, `disk_daily`.

Some things are left out on purpose. No event says which site, even as a category. Whether an agent works on a signed-in site is a yes or no worked out on the Mac, never the site. See `agent_script_ran`.

## Where it goes

Events go to PostHog, over HTTPS, in batches at most once a minute. Unsent events wait in `<profile>/telemetry/pending.jsonl` for the next launch.

Each event asks PostHog to keep no person profile (`$process_person_profile: false`) and to skip the GeoIP lookup (`$geoip_disable: true`). The PostHog project should also have "Discard client IP data" on.

## What every event carries

| Property | Example | What it is |
| --- | --- | --- |
| `distinct_id` | a random UUID | The install ID, in `<profile>/telemetry/id`. Not tied to you or your Mac. |
| `$session_id` | a random UUID | New on each launch. |
| `$lib_version` | `0.1.0` | tandem's version, as the app bundle's `CFBundleShortVersionString` gives it. |
| `$os_version` | `15.2` | The macOS version. |
| `arch` | `aarch64` | The chip. |
| `channel` | `release` or `dev` | Which kind of build sent it. Set by `TANDEM_TELEMETRY_CHANNEL=release` when `just release` builds. Any other build, and every debug build, says `dev`. |
| `install_week` | `3` | Whole weeks since this install began, from the install ID file's age. For retention by week since install. |
| `install_kind` | `person`, `maker` or `automation` | Whose install this is, worked out on the Mac. See [People, not installs](#people-not-installs). |

## People, not installs

One install ID is one profile on one Mac. To count people, the dashboard counts install IDs with `channel` `release` and `install_kind` `person`. The kind is worked out on the Mac at each launch, from facts that say nothing about who you are:

- `automation` when `CI` or `GITHUB_ACTIONS` is set, a script chose the profile with `TANDEM_PROFILE`, or the Mac is virtual (`kern.hv_vmm_present`). Hosted CI runners are all virtual Macs, and every test script sets `TANDEM_PROFILE`. Someone who runs tandem in a virtual Mac counts here too.
- `maker` when `~/Library/Application Support/tandem/maker` exists. Run `just telemetry-maker` once on each Mac of ours. It covers every profile on that Mac.
- `person` otherwise.

`update_check` is not a count of people. Sparkle checks every hour, and each check has a fresh random ID. Events sent before `install_kind` existed have none, and the dashboard counts them as people.

## Usage events

Sent while "Share anonymous usage" is on.

| Event | Properties | When |
| --- | --- | --- |
| `app_started` | `first_run`, `previous_exit`: `clean`, `unclean` or `unknown` | tandem launched. `previous_exit` says whether the run before quit normally. `unclean` means it crashed, was killed or lost power. See [crash-free sessions](#crash-free-sessions). |
| `app_launched` | `launch_ms`, `cef_ms`, `window_ms`, `first_page_ms`, `first_page_failed`, `mcp_ms`, `restore_ms`, `tabs`, `spaces`, `slow` | The launch finished. Each `_ms` is from process start, as in [performance](performance.md#launch). `first_page_ms` is left out with no tab open, `mcp_ms` when the MCP server failed, and `restore_ms` on a fresh profile. `tabs` and `spaces` are how many were restored. |
| `app_quit` | `minutes` | tandem quit. Minutes since launch. |
| `command_used` | `command`, such as `new_tab` or `split_toggle`, and `via`: `keyboard`, `menu`, `mouse`, `command_bar`, `tab_menu` or `other` | A shortcut, menu item, toolbar button or command bar command ran. Names are in `model/keys/command_name.rs`. `via` says how you asked: a shortcut, a menu item picked with the pointer, a toolbar or sidebar button, or the command bar. |
| `feature_used` | `feature` and `via`, as on `command_used`, plus `swipe` and `auto` | You used a feature that is not a command. `feature` is one of `tab_selected`, `essential_opened`, `pinned_opened`, `folder_toggled`, `space_switched`, `glance_opened`, `glance_kept`, `web_panel_opened`, `pip_opened`, `quick_window_opened`, `auto_archive` (tandem archived stale tabs) or `site_rule_added`. Not which tab, page, space or rule. |
| `tab_menu_used` | `action`, such as `add_essential` or `split` | You picked an item in a tab, folder, space, panel or tab row menu. Names are `TabAction::name` in `model/tab_menu.rs`. Never the space or profile it names. |
| `usage_daily` | `windows`, `tabs`, `spaces`, `essentials`, `pinned`, `folders`, `web_panels`, `tailors`, `site_rules`, `default_browser`, `blocking`, `archive_after_hours`, `unload_idle`, `imported_from` | Once a UTC day, with the first resource sample. Counts of what your tandem keeps, whether it is your default browser, whether blocking and tab unloading are on, the auto-archive time, and which browsers you imported from, such as `["arc"]`. Never a name, site or page. `default_browser` is left out when tandem does not run from its app bundle. |
| `disk_daily` | `total_mb`, `profile_mb`, `http_cache_mb`, `code_cache_mb`, `spaces_mb`, `components_mb`, `other_mb` | Once a UTC day, with `usage_daily`. How much disk tandem's folders take, in whole MB, measured on a thread of its own. `profile_mb` is tandem's own profile, such as history and pictures. The cache parts are the main profile's Chromium caches, `spaces_mb` the profiles of named spaces, `components_mb` what Chromium downloads by itself, such as speech models and Widevine, and `other_mb` the rest of Chromium's folders. The parts add up to `total_mb`. Sizes only, never a path or a file name. |
| `command_bar_picked` | `outcome`: `switch_tab`, `open_tab`, `open_background`, `navigate`, `run` or `reopen` | You picked a result in the command bar. Not what you typed or where it went. |
| `welcome_step` | `step`: `import`, `essentials`, `agents` or `default_browser`, and `ended`: `done`, `passed` or `left` | You got past a step of the first-run welcome. `done` means you did it, `passed` that you went on without, and `left` that you left the welcome there. Not which browser, site or agent. |
| `agent_setup` | `client`, a bucket as on `agent_connected`, `outcome`: `connected`, `temporary_place`, `app_moved`, `config_unreadable`, `config_io` or `config_changed`, and `place`: `welcome` or `agents_page` | You pressed Connect on an agent app. `connected` means its config was read back and runs this tandem. `temporary_place` means tandem ran from its disk image, and `app_moved` that it moved since it started. The others say the app's config could not be parsed, read or written, or that another app changed it meanwhile. Never the config, a path or an error's message. |
| `agent_connected` | `client` and `agent_session` | An agent connected over MCP. `client` is a bucket of the name its MCP client gives: `claude-code`, `claude-desktop`, `t3-code`, `codex`, `cursor`, `windsurf`, `vscode`, `zed`, `cline`, `goose`, `opencode`, `gemini` or `other`. Never the name itself, which a home-made client could fill with anything. |
| `agent_tool_called` | `tool`, such as `execute` or `screenshot`, `ok`, `error`, `duration_ms`, `agent_session` and `call` | An agent called a tool. Not its arguments or its answer. A tool name tandem does not have is sent as `unknown`. See [agent sessions](#agent-sessions). |
| `agent_script_ran` | `agent_session`, `ok`, `error`, `failed_op`, `duration_ms`, `signed_in`, `calls`, and `op_<name>` for each API call it made, such as `op_click: 3` | An agent's `execute` run ended. `op_` names are the code mode API's own, from `OPS` in `tandem-mcp/src/code/api.rs`, so `op_openTab` counts tabs opened, `op_takeTab` tabs taken from you and `op_requestHuman` hand-offs. On a failure, `error` is one of `api`, `timeout`, `memory`, `stopped`, `syntax`, `type`, `reference`, `thrown` or `other`, and `failed_op` names the API call that threw, if one did. `signed_in` says whether the agent's tab looked signed in when the run ended. tandem reads the page's cookies on your Mac and sends only yes or no: never the site, a cookie's name or its value. A cookie named like a session (`session`, `auth`, `token`, `login` and so on) that is not an analytics or consent cookie counts as signed in. It is a guess, read as a trend. It is left out when the human holds the tab or it could not be told within a second. Never the code, its result or the error's message. |
| `human_request_resolved` | `by`: `human` or `agent`, and `wait`, a bucket: `under_10s`, `under_1m`, `under_5m`, `under_30m`, `under_1h`, `under_1d` or `over_1d` | An agent's `requestHuman` ended: you handed the tab back, or the agent took it back. `wait` is how long it waited. |
| `control_changed` | `to`: `human` or `agent`, and on a takeover `last_tool` and `last_tool_ago_ms` | You took over a tab or handed it back. On a takeover, the name of the agent's last tool call on that tab and the milliseconds since it began. Left out if the agent made none. |
| `page_load_failed` | `code`, Chromium's net error number, and `kind`: `dns`, `connection`, `timeout`, `certificate`, `blocked`, `http`, `offline`, `aborted` or `other` | A tab showed a problem page. |
| `page_crashed` | `status`, CEF's termination status | A tab's page process ended without being asked to. |
| `page_unresponsive` | `ended`: `recovered`, `reloaded`, `waited` or `closed`, and `wait`, a bucket as on `human_request_resolved` | A tab's page stopped responding, sent once the hang ends. `recovered`: the page answered again. `reloaded`, `waited`: you picked that on the hang page. `closed`: the tab closed or unloaded while hung. |
| `missing_feature` | `feature`: `drm` | A site wanted something tandem cannot do yet. `drm`: a page asked for Widevine and its license was refused, sent once per notice shown, not per retry. `extension`, `password_fill` and `translate` are on the list for later and not sent yet. See [not measured yet](#not-measured-yet). |
| `tab_reopened` | `since_close`, a bucket as on `human_request_resolved` | You reopened the last closed tab. How long after it closed. A quick reopen means the close was a mistake. |
| `page_loads` | `loads`, `p50_ms`, `p90_ms`, `max_ms`, `under_1s`, `under_3s`, `under_10s`, `over_10s` | How long pages took to load since the last one, sent with each `resources_sampled`. A load runs from a tab starting to load to it stopping. Each bucket counts loads up to its limit and above the one before. Failed loads and private windows are left out. Not sent when nothing loaded. |
| `responsiveness_sampled` | `interactions`, `instant_pct`, `input_events`, `slow_inputs`, `input_lag_p95_ms`, `actions`, `action_p50_ms`, `action_p95_ms`, `hangs`, `hang_max_ms`, `hangs_front`, `hang_front_max_ms`, `hangs_waiting`, `hangs_tandem`, `hangs_chromium`, `hangs_appkit`, `hangs_system`, `hangs_unsampled`, `hangs_stalled`, `hang_front_place`, `hang_front_module`, `page_views`, `inp_p75_ms` | How responsive tandem was since the last one, sent with each `resources_sampled`. Interactions are chrome actions and page interactions timed to a frame, and `instant_pct` the share under 50 ms. Input is clicks, keys, scrolls and gestures. Hangs are main thread stalls over 100 ms. `hangs_front` are those while tandem was the active app with a window on screen, the ones you could feel. `hangs_<place>` count hangs by where a stack sample found the main thread: idle and `waiting` on Chromium's task queue, or busy in tandem, Chromium, AppKit or another system library. `unsampled` hangs ended before a sample, and `stalled` ones lasted long enough that the watcher thread must have been held up too, so the whole app stopped. `hang_front_place` is where the longest hang in front sat, and `hang_front_module` its Rust module, such as `tandem_ui_mac::mac::controller`, only when it sat in tandem's own code. Both left out with no hang in front. `inp_p75_ms` is the 75th percentile of page views' INP, left out with none. Never a site. See [performance](performance.md#responsiveness). Not sent when nothing was measured. |
| `load_phases` | `loads`, `reloads`, `back_forward`, `prerendered`, `cached`, and `<phase>_p50_ms` and `<phase>_p90_ms` for each phase timed: `start`, `dns`, `connect`, `server`, `download`, `render`, `first_paint`, `largest_paint`, `loaded` | Where page load time went since the last one, sent with each `resources_sampled`, from each page's own Navigation Timing and paint timing. Only pages that loaded while you could see them. Counts and milliseconds only, never a site. See [performance](performance.md#where-load-time-went). Not sent when nothing loaded. |
| `pages_served` | `pages`, a count for each source: `ahead_commandbar`, `ahead_hover`, `prerender`, `prefetch`, `bfcache`, `frame`, `http_cache`, `warm`, `cold`, and `<source>_p50_ms` and `<source>_p90_ms` for each source with a timed wait | How the pages you waited on were served since the last one, sent with each resource sample. One count per page: loaded ahead for the command bar or on a sidebar row's hover, prerendered on hover, its document prefetched by link ahead, restored from the back/forward cache, covered by its last frame or picture, from the HTTP cache, over a connection already open, or over a new one. A page loaded ahead in a hidden tab counts when you open it. The wait is to the first paint, to the commit for a cached step or a page loaded ahead (0 if it had committed), and not timed for a frame, which shows with the change. Every count is sent, the waits only where some were timed. Private windows and agents' pages are left out. Counts and milliseconds only, never a site. See [performance](performance.md#pages-served). Not sent when no page was served. |
| `resources_sampled` | `reason`: `periodic` or `quit`, `windows`, `tabs`, `loaded_tabs`, and `total_mb`, `browser_mb`, `renderer_mb`, `renderers`, `gpu_mb`, `utility_mb`, `other_mb` | What tandem holds open and the memory it takes. Five minutes after launch, every 15 minutes after that, and on quit. `loaded_tabs` are tabs with a page in memory. Memory is by process role, in whole MB, as in [performance](performance.md#memory). It is left out if it could not be read. |
| `tab_reloads` | `unloads_idle`, `unloads_pressure`, `freed_mb_idle`, `freed_mb_pressure`, `returns_idle`, `returns_pressure`, `return_p50_ms`, `return_p90_ms`, `switches`, `steps`, `step_misses`, `step_miss_p50_ms`, `warn_minutes`, `critical_minutes`, `swapped_out_mb` | What memory savings cost since the last one, sent with each `resources_sampled`: tabs unloaded and the renderer memory that freed, by reason, with unloads while the human was away counted as idle, returns to an unloaded tab and the wait until it loaded, switches to a tab shown before, back and forward steps and those the back/forward cache missed, and the minutes macOS reported memory pressure and what it swapped out. See [performance](performance.md#what-savings-cost). Private windows are left out. Not sent when nothing happened. |
| `setting_changed` | `section`, such as `appearance` | You changed a setting. Not its new value. |
| `import_finished` | `browser`, such as `safari` | An import finished. Not what it brought in. |
| `tailor_saved` | `made_by`: `you` or `agent`, `has_js` | You approved a tailor. Not its site, name or code. Only while tailors are on. |

### Not measured yet

These were asked for and are left for later, each with a reason.

- **An extension install with extensions off, a password fill with nothing to fill, a page that needs translating.** `missing_feature` has a word for each, but tandem has no place that sees these yet. Record `Event::MissingFeature` from the code that first notices them.
- **Page comments an agent picks up.** Being built on another branch. A new code mode call needs nothing here: `agent_script_ran` counts every name in `OPS`, as it already counts console and network reads as `op_logs`. A new event for comments adds a variant, a row here, and an example in `src/event/allowlist.rs`.

### Agent sessions

Each MCP connection gets a random `agent_session` ID, made when the agent connects and forgotten when it goes. It is not the install ID or the agent's ID in tandem. With `call`, the place of each call in its connection starting at 1, it shows the order of an agent's calls, so retries and loops can be seen. `duration_ms` is how long the call took.

`error` is sent only when `ok` is false. It is one of a fixed list, never the error's message:

| `error` | What went wrong |
| --- | --- |
| `unknown_tab` | No tab with that ID. |
| `not_owner` | The tab belongs to another agent. |
| `paused` | The human has the tab. |
| `agent_paused`, `stopped` | The human paused or stopped the agent on the agents page. |
| `no_backend` | The engine asked for is not running. |
| `engine_unsupported`, `engine_navigation`, `engine_script`, `engine_closed` | The engine refused, the load failed, a page script failed, or the page was closed. |
| `stale_ref`, `obscured`, `timeout` | The node is gone, something covers it, or the page did not get there in time. |
| `refused` | The page cannot take the action now, such as while a dialog is open. |
| `unknown_download`, `download_pending`, `download_failed`, `not_text`, `download_io` | No such download, it is still running, it failed, it is not text, or it could not be read. |
| `upload_refused` | The upload named a file outside the allowed folders. |
| `humans_tab`, `not_taken` | The agent tried to close a tab it took from the human, or to give back a tab it opened itself. |
| `invalid_params`, `unknown_tool`, `internal`, `other` | The call itself was wrong, or failed outside the broker. |
| `tool_error` | The tool answered with an error, as `execute` does when the agent's code throws. |

## Crash and error reports

Sent while "Send crash reports" is on.

| Event | Properties | When |
| --- | --- | --- |
| `$exception` | type, message, stack frames with each native frame's `image_offset`, `process`, `crate`, `error_kind`, `$exception_fingerprint`, `crashed_version`, `image_uuids` (each binary's name and UUID) | tandem crashed, sent on the next launch. A release sends only crashes of release builds and a dev build only those of dev builds. See below for how reports are grouped. |
| `error_logged` | `target`, such as `tandem_shell::agents`, `crate`, such as `tandem_shell`, and `at`, a source file and line | Code logged an error. Each place once per launch. Not the message. |
| `store_recovered` | `store`: `session`, `settings` or `permissions`, and `outcome`: `backup` or `fresh` | A saved file was damaged at launch. `backup`: the copy from the write before was used. `fresh`: nothing could be used, so that file started empty. Not the file's path or what it held. |

Crash reports come from two places.

1. Rust panics. A panic hook writes a report to `<profile>/telemetry/crashes/` as tandem goes down.
2. Native crashes, such as a fault inside Chromium. macOS writes those to `~/Library/Logs/DiagnosticReports/`. tandem reads only its own reports there, only ones newer than the last it saw, and never deletes them.

Reports are grouped by `$exception_fingerprint`, which PostHog's error tracking uses as the issue. It is a hash of the exception type, the process, and the names of up to three frames: tandem's own innermost frames when there are any, or else the innermost frames. Offsets and the per-build hashes in mangled Rust names are taken out first, so one bug keeps one issue across builds. `crate` names the tandem crate the crash happened in, such as `tandem_broker`, or `cef`, `system` or `other` for one outside tandem's code. `error_kind` is the exception type, such as `EXC_BAD_ACCESS` or `panic`.

A report keeps the exception type, a short message and up to 40 frames of function and binary names. Source paths are cut to the repo, as in `crates/tandem-broker/src/lib.rs`. URLs, emails and other paths in a message become `<url>`, `<email>` and `<path>`, and the message is cut to 300 characters. Registers, memory and the other threads are never read.

### Crash-free sessions

The share of runs that ended normally. Each launch leaves a marker, `<profile>/telemetry/running`, and a normal quit removes it. The next launch's `app_started` reports `previous_exit`. In PostHog SQL:

```sql
SELECT countIf(properties.previous_exit = 'clean')
     / countIf(properties.previous_exit IN ('clean', 'unclean')) AS crash_free
FROM events
WHERE event = 'app_started' AND timestamp > now() - INTERVAL 30 DAY
```

A run counts against the rate if it crashed, was force quit, was killed or lost power. A run that never launches again is not counted. `$exception` says which crashes were tandem's own.

## Update checks

A release build asks the site for `/appcast.xml` to learn whether a new version is out. The site, not the app, counts each request, so this is separate from the switches above.

| Event | Properties | When |
| --- | --- | --- |
| `update_check` | `app_version`, read from Sparkle's user agent | A release build checked for updates. A random ID each time, never the install ID, and no person profile. |

Turning off "Update automatically" in Settings, Updates stops the daily check. Check for updates still asks when you choose it.

## Feedback

Help, "Send feedback" and Settings, Privacy, "Send feedback" open a small form: a message, an optional email and a Send button. It is not telemetry and follows its own rules.

- Nothing is sent until you press Send. Then one event goes, and nothing is kept to retry.
- It is sent even when the usage switch is off or `DO_NOT_TRACK` is set, because pressing Send is the choice to share it.
- It carries only what you wrote, the email if you gave one, tandem's version and build, and the macOS version. Never the current URL, a title, a tab or anything from a page.
- It never uses the install ID. Each message has its own random ID, so it cannot be joined to usage events. Like every event it asks for no person profile and no GeoIP lookup.
- It is not written to `sent.jsonl`. You saw what you sent in the form.
- The code is `crates/tandem-telemetry/src/feedback.rs`. A test, `the_payload_holds_only_allowed_fields`, fails if the event carries anything else.

It goes to the same PostHog project as a response to the "In-app feedback" survey, an API survey with two open questions: "What would you like to tell us?" and "Email, if you'd like a reply". The event is PostHog's own `survey sent`:

| Property | What it is |
| --- | --- |
| `$survey_id` | The survey's ID, from `TANDEM_FEEDBACK_SURVEY` at build time |
| `$survey_submission_id` | A random UUID for this message. Also the event's `distinct_id` |
| `$survey_completed` | Always `true` |
| `$survey_questions` | The two questions' text |
| `$survey_response` | The message |
| `$survey_response_1` | The email. Left out when none was given |
| `app_version`, `app_build` | tandem's version and build, from the app bundle |
| `$os`, `$os_version` | `macOS` and its version |
| `$lib` | `tandem` |

A build can send feedback only with both `TANDEM_TELEMETRY_KEY` and `TANDEM_FEEDBACK_SURVEY`, and never as a debug build. Any other build says so in the form: "Feedback can't be sent from this build."

To read it, open the survey in PostHog: Surveys, "In-app feedback". Each message is a row, with the email beside it when given.

## Dashboard

The tandem usage dashboard in PostHog has one insight for each question above, each a HogQL query. They live in `scripts/telemetry/dashboard.py`, so a change to them is reviewed like code. Each counts `channel = release` only, so it shows the people trying tandem and not our own builds. Dev builds made with the key still send, as `channel = dev`. Swap the filter in a query to `dev`, or drop it, to see them.

To make the dashboard, run this once with the PostHog project ID and a personal API key that can write dashboards. It prints the dashboard's link.

```sh
POSTHOG_PROJECT=... POSTHOG_PERSONAL_API_KEY=phx_... scripts/telemetry/dashboard.py
```

`scripts/telemetry/dashboard.py --print` prints the queries and sends nothing.

## Adding an event

1. Write down which question above it answers. If it answers none, it is not needed.
2. Add a variant to `Event` in `crates/tandem-telemetry/src/event/mod.rs`, with its name in `NAMES` and its properties. Use names we choose, counts, buckets and codes. Never a string a page or the human wrote.
3. Add an example to `examples()` in `src/event/allowlist.rs`, and each string property to `strings_allowed()` there.
4. Add a row to the tables above. A test fails until the row exists.
5. Call `tandem_telemetry::record(Event::...)` where it happens. It never blocks, and does nothing while the switch is off.

Keep the volume sane. Nothing per keystroke, per frame or per page view. Sum high-frequency things up and send them with the resource sample, as `page_loads` does, or once a day, as `usage_daily` does.

## Building a release that sends

`just release` refuses to build without `TANDEM_TELEMETRY_KEY`, and stamps its build `channel = release`:

```sh
TANDEM_TELEMETRY_KEY=phc_... just release 1.2.3
```

Any other build with the key sends as `channel = dev`, such as the maker's own:

```sh
TANDEM_TELEMETRY_KEY=phc_... TANDEM_VERSION=0.0.0 just dmg
```

A debug build never sends, key or not.

`TANDEM_FEEDBACK_SURVEY` is the ID of the "In-app feedback" survey. Without it the build can't send feedback:

```sh
TANDEM_TELEMETRY_KEY=phc_... TANDEM_FEEDBACK_SURVEY=0190... just release 1.2.3
```

`TANDEM_TELEMETRY_HOST` picks another PostHog host. It must be `https://`. The default is `https://eu.i.posthog.com`. The key is a PostHog project key: it can send events, not read them.
