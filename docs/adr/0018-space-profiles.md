# 0018. Space profiles

- Status: proposed
- Date: 2026-11-27, folders fixed on 2026-12-10

## Context

People keep separate logins for work and personal life. Until now every space in a window shared one Chromium request context, so signing in to a work account in one space signed in every space. Opening a second window does not help: normal windows share the same context too.

## Decision

Every space belongs to a profile. The Default profile is the browser's own session, the one every space used before. Named profiles, such as Work or Personal, each have a `SessionId` that stays the same across launches.

- The model lives in `tandem-ui-mac::model::profile`. A space stores its profile as `Option<SessionId>`, `None` for Default. Each profile has its own Essentials grid. A space shows the grid of its profile, and an Essential loads in its grid's profile. Since every space is its own profile, each space has its own Essentials.
- A tab loads in its space's profile. `Browser::profile_of` answers which one. A page cannot change context, so when a tab moves to a space in another profile, `Browser::stale_views` names it and the chrome drops its page. It loads again in the new profile when it is next shown.
- `ContentSource::view_for_tab` receives the profile. The shell loads Default pages in the global context and each named profile in its own on-disk context, `tandem_engine_cef::profile::ProfileContext`, at `<cef cache>/space-<session>`. CEF takes only a direct child of the root cache path. See "On disk" below.
- The profile's `SessionId` also keys its `tandem-session` cookie jar, so the light engine keeps the same separation once tabs reach it.
- Private windows ignore profiles. They keep their one in-memory context, see ADR 0010.
- The session file, version 4, saves the named profiles and each space's profile. A space naming a profile that is gone reads as Default. Since version 8 each named profile also saves its own Essentials. Default's stay at the top level, so older files keep theirs in Default.
- A space and its profile are one thing to the human. Every new space gets a fresh profile named after it, and renaming the space renames the profile. The first space of a new browser uses Default. There is no profile picker: the new space sheet asks only for a name, and the space menu has no Profile submenu. Spaces saved before this keep the profile they had, so two older spaces may still share Default.

## Consequences

- Logins in one profile never show in another, and survive relaunch.
- A new space starts signed out of every site, since its profile is new. Moving a tab to another space reloads it there, and unsaved form input on it is lost.
- A profile is renamed with its space. tandem has no way to delete a space yet. Closing a window while others stay open drops its spaces, and deletes their profiles. See "On disk" below.
- Agent tabs still open in the broker's default session. Giving agents a space's profile is later work.

## On disk

Until 2026-12-10 the folder was `<cef cache>/profiles/<session>`. CEF accepts a profile only in a folder directly under its root cache path. For any other it logs `Cannot create profile at path` and uses a profile in memory. So every space but the first lost its cookies and storage at quit. Release 0.1.0 does this. A relaunch on a temp profile showed it, with Default as the control.

1. **Each named profile is in `<cef cache>/space-<session>`**, beside `Default`. `tandem-engine-cef/src/profile_dirs.rs` owns the names.
2. **Nothing moves on an update from 0.1.0.** Default keeps its folder. The other spaces had nothing on disk, so they start signed out once more, and stay signed in after that. The empty folders 0.1.0 left are removed.
3. **A dropped profile is deleted at the next launch.** When a window leaves the session file for good, the same write names its profiles in `dropped_profiles`. The next launch renames their folders before any page loads, then deletes them on a thread of their own, and drops their pictures from the picture book. A profile that a saved window still names is never deleted. tandem does not delete every folder the session does not name: a damaged session file, or one from another profile, would then cost sign-ins. A way to delete a space should use the same list. Chromium's `Local State` keeps the deleted folder's name, a random ID, and nothing about the sites.
4. **Chromium saves no history in a named profile.** Once on disk, Chromium would list every page in the profile's `History`, which "Clear browsing history" does not reach. `history.saving_disabled` is set before the first page. Visited links keep their plain color there, as they did in memory. Default still has that file. Clearing it is a decision of its own.
5. **The key is the one Default uses.** Chromium has one per process: the Keychain item in a signed build, the mock key in a dev build. See ADR 0073.
6. **Extensions run in every space.** In memory, a space had none. Chromium now installs each one in each profile, with its own storage, so a password manager extension is signed in to once per space. tandem's helper loads only when an extension is installed, since its worker takes a 16 MB renderer in every open profile for its first 30 seconds.
7. **Private windows are unchanged.** Their context has no folder, so it stays in memory.
8. **Saved passwords work only on the Default profile for now.** With `TANDEM_PASSWORDS=1`, a named profile would save into a store of its own, which no import reaches and no passwords page lists. So tandem leaves the password manager off there. Before this, those spaces filled from Default's store and could not save.

Site permissions, favicons, the picture book and history are tandem's own files, outside these folders. Memory is measured by process. None of them read a profile's folder.

`scripts/check/space-profile-check.py` repeats the relaunch, the update from an older build with `--before`, and the deletion.

### Cost

Measured on 2026-12-10 with release builds against main, on local pages. Medians, 4 to 16 runs.

| | main | now |
| --- | --- | --- |
| Launch, Default only (`just launch-test`) | 499 to 521 ms | 487 to 503 ms |
| Launch to first page, one named space | 541 ms | 570 ms |
| Launch to first page, five windows on five spaces | 679 ms | 741 ms |
| Browser and renderer memory, the same five, after 50 s | 195 MB | 207 MB |
| Disk for a space with one small page | 0 | 2.9 MB |

A profile opens when its first page loads, so a launch pays only for the spaces it shows. That is about 30 ms for one, and about 3 MB for each open space. GPU memory moved more between runs of one build than between builds, so it is left out. `just mem-quick`, on Default only, read 19 MB (2%) higher over two runs a build, with ranges that overlap.

### Next: one password store for every space

Sign-ins stay separate per space, and saved passwords are shared, so one import fills everywhere. The human agreed to this direction. It is not built.

- **The change.** In Chromium, `ProfilePasswordStoreFactory::GetForProfile` returns the Default profile's store for every regular profile. Saving, filling, importing and the passwords page all go through it. About 15 lines in a CEF patch of its own, and tandem then drops the check in `passwords/live.rs`.
- **Why a patch.** CEF has no setting for it. A link from one profile's `Login Data` to another's would put two SQLite writers with separate caches on one file, and break at a checkpoint or a schema change.
- **Agents.** ADR 0073 decision 6 holds. The password manager is switched per tab, not per store, and stays off in a tab an agent holds in any space. What changes is reach: a login saved in one space can fill in the human's tabs in all of them. Agent tabs load in Default, which already holds every imported login.
- **To check.** Shutdown order, since Default's store must outlive the other profiles' tabs. "Save", "update" and "never" from a space, then a fill in another. An agent taking over a tab in a space. Private windows still filling and never saving.
- **Cost.** One patch, a CEF build of about 3 minutes from the kept tree, and its place in `check-password-patches`. About a day with the checks. No memory cost expected.
