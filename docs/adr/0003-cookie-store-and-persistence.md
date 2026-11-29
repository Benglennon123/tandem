# 0003. Cookie store and persistence

- Status: superseded by [0026](0026-chromium-only.md)
- Date: 2026-11-25

## Context

Both engines read and write cookies through `tandem-session`. The light engine needs real RFC 6265 rules before its network layer lands. Logins must survive a restart of the daemon or the shell.

Callers are async engine code. They must not wait on disk when a response sets a cookie.

## Decision

- Parse `Set-Cookie` with the `cookie` crate. Apply the RFC 6265 storage and matching rules in `tandem-session` itself.
- Check public suffixes with the `psl` crate, which compiles the list in. No network fetch at runtime.
- Follow RFC 6265bis where browsers do: no `Secure` cookies from http, `SameSite=None` needs `Secure`, `__Secure-` and `__Host-` prefixes, and http cannot overwrite a `Secure` cookie.
- Persist one JSON file per session at `<profile>/cookies/<session-id>.json`, with a `version` field. Write to a temp file and rename.
- Write on one background thread. Changes are coalesced, so a burst of headers costs one write per session.
- Save only persistent cookies. Drop session cookies and expired cookies on load.
- The profile directory comes from `tandem_core::paths::default_profile_dir`.

## Consequences

Easier:

- The light engine's fetch only calls `set_cookie_header` and `cookie_header`.
- The files are easy to inspect and to migrate by bumping `version`.
- Tests run without network and use a temp dir.

Harder:

- Cookie values are stored in plain text on disk. Encryption at rest is a later decision.
- The public suffix list is fixed at build time. Updating it means bumping `psl`.
- A crash can lose changes still in the writer queue. Call `flush` before a planned exit.
