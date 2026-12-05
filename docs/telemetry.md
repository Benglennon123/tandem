# Telemetry

tandem can tell us how it is used and how it fails, so we can make it better. This page lists everything it can send. The code is `crates/tandem-telemetry`, and `Event` in `src/event.rs` is the same list in Rust. Keep the two in step.

## The rules

- Nothing personal leaves your Mac. No URL, page title, search, typed text, file path, cookie, password or page content is ever part of an event.
- Two switches, both in Settings, Privacy: usage, and crash reports. Each applies at once.
- `DO_NOT_TRACK=1` or `TANDEM_TELEMETRY=off` in the environment turns both off, whatever Settings say.
- Turning both off forgets the install ID. Turning them back on starts as a new install, not linked to the old one.
- Every event is written to `<profile>/telemetry/sent.jsonl` as well, so you can read exactly what was sent. Settings, Privacy, "Show what was sent" opens it in Finder. The log is kept under 1 MB.
- Only a release build made with `TANDEM_TELEMETRY_KEY` sends anything. A debug build, or a build from source without the key, writes the log and sends nothing. A fork never reports to us by accident.

Both switches are on by default. The first step of the welcome says so and shows both switches, so either can be turned off before anything else. Settings, Privacy has them too.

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

## Usage events

Sent while "Share anonymous usage" is on.

| Event | Properties | When |
| --- | --- | --- |
| `app_started` | `first_run`, `previous_exit`: `clean`, `unclean` or `unknown` | tandem launched. `previous_exit` says whether the run before quit normally. `unclean` means it crashed, was killed or lost power. See [crash-free sessions](#crash-free-sessions). |
| `app_launched` | `launch_ms`, `cef_ms`, `window_ms`, `first_page_ms`, `first_page_failed`, `mcp_ms`, `restore_ms`, `tabs`, `spaces`, `slow` | The launch finished. Each `_ms` is from process start, as in [performance](performance.md#launch). `first_page_ms` is left out with no tab open, `mcp_ms` when the MCP server failed, and `restore_ms` on a fresh profile. `tabs` and `spaces` are how many were restored. |
| `app_quit` | `minutes` | tandem quit. Minutes since launch. |
| `command_used` | `command`, such as `new_tab` or `split_toggle` | A shortcut, menu item or command bar command ran. Names are in `model/keys/command_name.rs`. |
| `command_bar_picked` | `outcome`: `switch_tab`, `open_tab`, `navigate`, `run` or `reopen` | You picked a result in the command bar. Not what you typed or where it went. |
| `agent_connected` | `client`, such as `claude-code`, and `agent_session` | An agent connected over MCP. The name its MCP client gives. |
| `agent_tool_called` | `tool`, such as `execute` or `screenshot`, `ok`, `error`, `duration_ms`, `agent_session` and `call` | An agent called a tool. Not its arguments or its answer. See [agent sessions](#agent-sessions). |
| `control_changed` | `to`: `human` or `agent`, and on a takeover `last_tool` and `last_tool_ago_ms` | You took over a tab or handed it back. On a takeover, the name of the agent's last tool call on that tab and the milliseconds since it began. Left out if the agent made none. |
| `page_load_failed` | `code`, Chromium's net error number | A tab showed a problem page. |
| `page_crashed` | `status`, CEF's termination status | A tab's page process ended without being asked to. |
| `page_unresponsive` | none | A tab's page stopped responding. |
| `page_loads` | `loads`, `p50_ms`, `p90_ms`, `max_ms`, `under_1s`, `under_3s`, `under_10s`, `over_10s` | How long pages took to load since the last one, sent with each `resources_sampled`. A load runs from a tab starting to load to it stopping. Each bucket counts loads up to its limit and above the one before. Failed loads and private windows are left out. Not sent when nothing loaded. |
| `responsiveness_sampled` | `interactions`, `instant_pct`, `input_events`, `slow_inputs`, `input_lag_p95_ms`, `actions`, `action_p50_ms`, `action_p95_ms`, `hangs`, `hang_max_ms`, `page_views`, `inp_p75_ms` | How responsive tandem was since the last one, sent with each `resources_sampled`. Interactions are chrome actions and page interactions timed to a frame, and `instant_pct` the share under 50 ms. Input is clicks, keys, scrolls and gestures. Hangs are main thread stalls over 100 ms. `inp_p75_ms` is the 75th percentile of page views' INP, left out with none. Counts and milliseconds only, never a site. See [performance](performance.md#responsiveness). Not sent when nothing was measured. |
| `resources_sampled` | `reason`: `periodic` or `quit`, `windows`, `tabs`, `loaded_tabs`, and `total_mb`, `browser_mb`, `renderer_mb`, `renderers`, `gpu_mb`, `utility_mb`, `other_mb` | What tandem holds open and the memory it takes. Five minutes after launch, every 15 minutes after that, and on quit. `loaded_tabs` are tabs with a page in memory. Memory is by process role, in whole MB, as in [performance](performance.md#memory). It is left out if it could not be read. |
| `tab_reloads` | `unloads_idle`, `unloads_pressure`, `freed_mb_idle`, `freed_mb_pressure`, `returns_idle`, `returns_pressure`, `return_p50_ms`, `return_p90_ms`, `switches`, `steps`, `step_misses`, `step_miss_p50_ms`, `warn_minutes`, `critical_minutes`, `swapped_out_mb` | What memory savings cost since the last one, sent with each `resources_sampled`: tabs unloaded and the renderer memory that freed, by reason, returns to an unloaded tab and the wait until it loaded, switches to a tab shown before, back and forward steps and those the back/forward cache missed, and the minutes macOS reported memory pressure and what it swapped out. See [performance](performance.md#what-savings-cost). Private windows are left out. Not sent when nothing happened. |
| `setting_changed` | `section`, such as `appearance` | You changed a setting. Not its new value. |
| `import_finished` | `browser`, such as `safari` | An import finished. Not what it brought in. |
| `tailor_saved` | `made_by`: `you` or `agent`, `has_js` | You approved a tailor. Not its site, name or code. Only while tailors are on. |
| `comment_added` | `by`: `you` or `agent` | A page comment was saved. Not its text, page, element or screenshot. Only while comments are on. |
| `comment_resolved` | none | An agent resolved a page comment. Not its reply. Only while comments are on. |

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
| `$exception` | type, message, stack frames, `process` | tandem crashed, sent on the next launch. |
| `error_logged` | `target`, such as `tandem_shell::agents`, and `at`, a source file and line | Code logged an error. Each place once per launch. Not the message. |
| `store_recovered` | `store`: `session`, `settings` or `permissions`, and `outcome`: `backup` or `fresh` | A saved file was damaged at launch. `backup`: the copy from the write before was used. `fresh`: nothing could be used, so that file started empty. Not the file's path or what it held. |

Crash reports come from two places.

1. Rust panics. A panic hook writes a report to `<profile>/telemetry/crashes/` as tandem goes down.
2. Native crashes, such as a fault inside Chromium. macOS writes those to `~/Library/Logs/DiagnosticReports/`. tandem reads only its own reports there, only ones newer than the last it saw, and never deletes them.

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

A release build asks the site for `/appcast.xml` to learn whether a new version is out. See ADR 0023. The site, not the app, counts each request, so this is separate from the switches above.

| Event | Properties | When |
| --- | --- | --- |
| `update_check` | `app_version`, read from Sparkle's user agent | A release build checked for updates. A random ID each time, never the install ID, and no person profile. |

Turning off "Update automatically" in Settings, Updates stops the daily check. Check for updates still asks when you choose it.

## Adding an event

1. Add a variant to `Event` in `crates/tandem-telemetry/src/event.rs`, with its name and properties. Use names we choose, counts and codes. Never a string a page or the human wrote.
2. Add a row to the tables above.
3. Call `tandem_telemetry::record(Event::...)` where it happens. It never blocks, and does nothing while the switch is off.

A review that adds an event checks the row exists here.

## Building a release that sends

```sh
TANDEM_TELEMETRY_KEY=phc_... TANDEM_VERSION=1.2.3 just dmg
```

`TANDEM_TELEMETRY_HOST` picks another PostHog host. It must be `https://`. The default is `https://eu.i.posthog.com`. The key is a PostHog project key: it can send events, not read them.
