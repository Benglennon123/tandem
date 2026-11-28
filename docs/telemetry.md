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
| `$lib_version` | `0.1.0` | tandem's version. |
| `$os_version` | `15.2` | The macOS version. |
| `arch` | `aarch64` | The chip. |

## Usage events

Sent while "Share anonymous usage" is on.

| Event | Properties | When |
| --- | --- | --- |
| `app_started` | `first_run` | tandem launched. |
| `app_quit` | `minutes` | tandem quit. Minutes since launch. |
| `command_used` | `command`, such as `new_tab` or `split_toggle` | A shortcut, menu item or command bar command ran. Names are in `model/keys/command_name.rs`. |
| `command_bar_picked` | `outcome`: `switch_tab`, `open_tab`, `navigate` or `run` | You picked a result in the command bar. Not what you typed or where it went. |
| `agent_connected` | `client`, such as `claude-code` | An agent connected over MCP. The name its MCP client gives. |
| `agent_tool_called` | `tool`, such as `navigate`, and `ok` | An agent called a tool. Not its arguments. |
| `control_changed` | `to`: `human` or `agent` | You took over a tab or handed it back. |
| `page_load_failed` | `code`, Chromium's net error number | A tab showed a problem page. |
| `page_crashed` | `status`, CEF's termination status | A tab's page process ended without being asked to. |
| `page_unresponsive` | none | A tab's page stopped responding. |
| `setting_changed` | `section`, such as `appearance` | You changed a setting. Not its new value. |
| `import_finished` | `browser`, such as `safari` | An import finished. Not what it brought in. |

## Crash and error reports

Sent while "Send crash reports" is on.

| Event | Properties | When |
| --- | --- | --- |
| `$exception` | type, message, stack frames, `process` | tandem crashed, sent on the next launch. |
| `error_logged` | `target`, such as `tandem_shell::agents`, and `at`, a source file and line | Code logged an error. Each place once per launch. Not the message. |

Crash reports come from two places.

1. Rust panics. A panic hook writes a report to `<profile>/telemetry/crashes/` as tandem goes down.
2. Native crashes, such as a fault inside Chromium. macOS writes those to `~/Library/Logs/DiagnosticReports/`. tandem reads only its own reports there, only ones newer than the last it saw, and never deletes them.

A report keeps the exception type, a short message and up to 40 frames of function and binary names. Source paths are cut to the repo, as in `crates/tandem-broker/src/lib.rs`. URLs, emails and other paths in a message become `<url>`, `<email>` and `<path>`, and the message is cut to 300 characters. Registers, memory and the other threads are never read.

## Update checks

A release build asks the site for `/appcast.xml` to learn whether a new version is out. See ADR 0022. The site, not the app, counts each request, so this is separate from the switches above.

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
