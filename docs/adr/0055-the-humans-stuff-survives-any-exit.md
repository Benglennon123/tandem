# 0055. The human's stuff survives any exit

- Status: accepted
- Date: 2026-12-04

## Context

One lost session can make someone give up on a browser. tandem keeps the human's windows, spaces and tabs in `session.json`, and their settings, site permissions and tailors in JSON files beside it. History and site rules are SQLite.

The session file was written atomically with a backup, but three gaps remained:

- Only the first window was saved. Every other window was gone after a relaunch, and closing the first window left the file holding tabs the human had closed.
- Each session write renamed the old file to the backup before moving the new one in. A crash between the two renames left no `session.json`, so loading fell back to the write before and lost the newest one.
- Settings, site permissions and tailors were renamed into place without a sync, and kept no backup. A damaged settings file reset every setting. A damaged permissions file left the human's answers unsaved for good. An unreadable settings file was overwritten with defaults on the next change.

## Decision

- `tandem-durable` owns writing and reading a profile file. A write syncs a temp file with `F_FULLFSYNC`, hard links the old file as `<name>.bak`, renames the temp file over the old one, and syncs the folder. There is never a moment with no file. A read tries the file, then the backup, and moves any file it cannot use to `<name>.bad`, never over an earlier one.
- The session, settings, site permissions and tailors all go through it.
- Every normal window is saved. The session file becomes version 7: the first window at the top level, the others in `windows`, in the order they opened. A window closed while others stay leaves the file. Windows closed while quitting, and the last window closed, stay.
- The session writer waits at most 1 s after a change, down from 3 s, and 300 ms after the last change, down from 500 ms. The write runs on the writer thread, so this costs no main thread time.
- `app_started` says whether the run before quit normally, and `store_recovered` says when a file was damaged. Neither carries a URL, title or path.

## Consequences

- A crash, forced quit or power loss costs at most the last second of changes to the session, and the last change to a settings, permissions or tailor file when that file is damaged. The crash test, `just crash-test`, measures it.
- Each settings, permissions and tailor write now waits for the disk, a few milliseconds on the main thread. These happen only on a human's action.
- Every format change needs a fixture profile in `crates/tandem-ui-mac/tests/fixtures/profiles/`. `the_newest_profile_has_todays_formats` fails until one is added.
- Split views, scroll places and back history are still not saved.
