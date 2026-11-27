# 0016. Space profiles

- Status: proposed
- Date: 2026-11-27

## Context

People keep separate logins for work and personal life. Until now every space in a window shared one Chromium request context, so signing in to a work account in one space signed in every space. Opening a second window does not help: normal windows share the same context too.

## Decision

Every space belongs to a profile. The Default profile is the browser's own session, the one every space used before. Named profiles, such as Work or Personal, each have a `SessionId` that stays the same across launches.

- The model lives in `tandem-ui-mac::model::profile`. A space stores its profile as `Option<SessionId>`, `None` for Default. Essentials belong to the window, so they always use Default.
- A tab loads in its space's profile. `Browser::profile_of` answers which one. A page cannot change context, so when a tab moves to a space in another profile, or its space switches profile, `Browser::stale_views` names it and the chrome drops its page. It loads again in the new profile when it is next shown.
- `ContentSource::view_for_tab` receives the profile. The shell loads Default pages in the global context and each named profile in its own on-disk context, `tandem_engine_cef::profile::ProfileContext`, at `<cef cache>/profiles/<session>`. Chromium requires it to sit inside the root cache path.
- The profile's `SessionId` also keys its `tandem-session` cookie jar, so the light engine keeps the same separation once tabs reach it.
- Private windows ignore profiles. They keep their one in-memory context, see ADR 0010.
- The session file, version 4, saves the named profiles and each space's profile. A space naming a profile that is gone reads as Default.
- The human picks a profile in the new space sheet, from the space header's context menu, or with "Change space profile" in the command bar. "New profile" makes one named after the space.

## Consequences

- Logins in one profile never show in another, and survive relaunch.
- Switching a space's profile reloads its open tabs. Unsaved form input on them is lost.
- Profiles cannot be renamed or deleted yet. A deleted profile would also need its directory and cookie jar removed.
- Agent tabs still open in the broker's default session. Giving agents a space's profile is later work.
