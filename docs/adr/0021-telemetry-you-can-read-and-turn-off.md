# 0021. Telemetry you can read and turn off

- Status: proposed
- Date: 2026-11-28

## Context

We want to know which features people use, which agent tools run, and where tandem fails and crashes. tandem is a browser and will be open source. A browser sees everything a person does, so people are right to distrust one that reports home. Anyone can read the code, so whatever we send has to hold up to being read.

## Decision

tandem sends anonymous usage and crash reports to PostHog, with two switches in Settings, Privacy. Both are on by default. The welcome's first step says so and shows both switches. `DO_NOT_TRACK=1` turns both off.

- Events are a closed Rust enum, `tandem_telemetry::Event`. A variant holds only names we chose, counts and error codes. Never a URL, title, search, typed text or path. `docs/telemetry.md` lists every one.
- Logged errors send only where they were logged, never their message.
- Crash reports come from a panic hook and from the `.ips` files macOS already writes. Messages are scrubbed of URLs, emails and paths, and frames carry names only.
- The install ID is random. Turning both switches off deletes it.
- Every event is also written to a local log the human can open from Settings.
- Only a release build made with `TANDEM_TELEMETRY_KEY` sends. Debug builds and builds from source without the key never do.
- One crate owns all of it, with one global `record` call that never blocks. Libraries call it like `tracing`: it does nothing until the app starts telemetry.

We looked at Sentry for crashes. PostHog's error tracking takes the same reports, and one service with one switch page is simpler to explain.

## Consequences

- Usage is measured from day one, without anyone setting anything up.
- A new event takes a row in `docs/telemetry.md` and a review of what it carries.
- We see no URLs, so "which sites break" can only be answered by net error codes and crash frames, not by site.
- Native crash frames are only as good as the symbols macOS resolved. Chromium frames often show as a binary and an offset.
- Forks that want their own reports build with their own key.
