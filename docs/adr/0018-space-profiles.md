# 0018. Space profiles

- Status: proposed
- Date: 2026-11-27

## Context

People keep separate logins for work and personal life. Until now every space in a window shared one Chromium request context, so signing in to a work account in one space signed in every space. Opening a second window does not help: normal windows share the same context too.

## Decision

Every space belongs to a profile. The Default profile is the browser's own session, the one every space used before. Named profiles, such as Work or Personal, each have a `SessionId` that stays the same across launches.

- The model lives in `tandem-ui-mac::model::profile`. A space stores its profile as `Option<SessionId>`, `None` for Default. Each profile has its own Essentials grid. A space shows the grid of its profile, and an Essential loads in its grid's profile. Since every space is its own profile, each space has its own Essentials.
- A tab loads in its space's profile. `Browser::profile_of` answers which one. A page cannot change context, so when a tab moves to a space in another profile, `Browser::stale_views` names it and the chrome drops its page. It loads again in the new profile when it is next shown.
- `ContentSource::view_for_tab` receives the profile. The shell loads Default pages in the global context and each named profile in its own on-disk context, `tandem_engine_cef::profile::ProfileContext`, at `<cef cache>/profiles/<session>`. Chromium requires it to sit inside the root cache path.
- The profile's `SessionId` also keys its `tandem-session` cookie jar, so the light engine keeps the same separation once tabs reach it.
- Private windows ignore profiles. They keep their one in-memory context, see ADR 0010.
- The session file, version 4, saves the named profiles and each space's profile. A space naming a profile that is gone reads as Default. Since version 8 each named profile also saves its own Essentials. Default's stay at the top level, so older files keep theirs in Default.
- A space and its profile are one thing to the human. Every new space gets a fresh profile named after it, and renaming the space renames the profile. The first space of a new browser uses Default. There is no profile picker: the new space sheet asks only for a name, and the space menu has no Profile submenu. Spaces saved before this keep the profile they had, so two older spaces may still share Default.

## Consequences

- Logins in one profile never show in another, and survive relaunch.
- A new space starts signed out of every site, since its profile is new. Moving a tab to another space reloads it there, and unsaved form input on it is lost.
- A profile is renamed with its space. Deleting a space does not delete its profile yet. That would also need its directory and cookie jar removed.
- Agent tabs still open in the broker's default session. Giving agents a space's profile is later work.
