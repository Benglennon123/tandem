# 0075. A passwords page in Settings

- Status: accepted on 2026-12-10. The human approved the look and the plan. Touch ID, the clipboard and the Mac locking are still to check by hand.
- Date: 2026-12-10

Answers work items 10 and 14 and open questions 1 and 6 of [0073](0073-import-and-fill-saved-passwords.md).

## Context

tandem saves and fills passwords, but nobody could see or delete what it saved. ADR 0073 keeps passwords off until they can.

- **Chromium's own page does not open.** In a background run on CEF 158.0.7, `chrome://version` loaded while `chrome://password-manager` and `chrome://settings/passwords` were aborted.
- **An agent shares the clipboard.** An agent's ⌘V runs a real paste in its tab. A password the human copies would be one key press away.
- **The store may hold a login more than once.** It keeps one entry for each form a login was used in. Deleting one of them leaves the rest to fill.

## Decision

1. **A native pane, Settings > Passwords, after Import.** It is listed only while passwords are on. It is AppKit views, not a web page, so it has no tab, snapshot or page screenshot for an agent to ask for, and no MCP call reaches the store.
2. **Sites and usernames show without Touch ID.** Show and Copy ask for it. So does nothing else: deleting needs no unlock.
3. **macOS asks, through `LAContext` and its device owner policy.** That is Touch ID, an Apple Watch or the Mac's password. A Mac with no password reveals nothing.
   - One unlock lasts 2 minutes. Then the password on screen goes too.
   - When the window loses focus the password hides. The unlock goes on, so the human can paste elsewhere and come back.
   - Leaving the page, the Mac locking or sleeping, and switching user end the unlock.
4. **Copying.** The password is marked `org.nspasteboard.ConcealedType`, as password managers do, so clipboard managers skip it. It stays off the clipboard other devices share. It is cleared after 60 seconds or when tandem quits, unless something else was copied since.
5. **Agents cannot read a concealed clipboard.** CEF patch 0014 refuses it in a tab an agent holds, for a paste and for a script alike. Both pass Chromium's `IsClipboardPasteAllowed`. This also covers what 1Password and others copy.
6. **Delete has no question, and Undo stays until the human leaves the page.** A login is every stored entry of its site and username, so all of them go and all come back. Undo lives in CEF's memory, with the hidden page below.
7. **"Never here" on the save card.** The site is listed under Never, and Remove takes it back. An update has no such button. The card also gets a hairline edge, the site's icon, and the username beside eight dots.
8. **CEF patch 0014 reads the store.** `Tandem.listPasswords`, `revealPasswords`, `removePasswords`, `restorePasswords` and `unblockPasswords`, on patch 0012's channel. The list carries no password. A reveal carries one. The store reports no failed write, so each change is read back before it is answered.
   - They go through a hidden page of tandem's own, as the import does. The patch answers only on a page that shows `about:blank`, has no opener and that no agent holds.
   - A store with no key says so, instead of reading as empty.
9. **Site icons are only those tandem already has.** Fetching them would tell every saved site at once that the human looked.
10. **No export.**

## Every space shows the same logins

The page has one list. ADR 0018 gives each space a profile of its own on disk, at `<cef cache>/profiles/<session>`. CEF takes only a direct child of its cache folder. It logs `Cannot create profile at path` and uses a profile in memory instead. The folders stay empty. Chromium sends the password store of such a profile to Default's, so every space fills from Default and only a Default space saves.

Fixing the path would give each space its own logins, and an import into Default would stop filling in the others. That is a decision of its own. The page would then need a menu of profiles.

## Checked

On 2026-12-10, in background runs on temp profiles with made-up logins and the mock keychain:

- List, reveal, delete, undo, and no undo once the page closed. A password with quotes, a backslash and a Chinese character came back the same.
- Two stored entries of one login show as one, go together and come back together.
- A never-saved site is listed and removed.
- A login the key does not open is not listed and stays in the store. See "When the key is missing or unreadable" in ADR 0073.

Not checked yet: Touch ID, the clipboard and its clearing, an agent's paste, the Mac locking, "Never here" on a real site, and the page with no key. The clipboard is the human's, so no background run touches it.

## Consequences

- The human can see, copy and delete what tandem saved. `passwords::enabled()` can turn passwords on in builds with the real key once the list above is checked. That is the human's call.
- Another CEF patch to keep. `check-password-patches.sh` asks for it before a build gets the Keychain.
- Software the human lets record or control the screen can see a password while it shows, and can press Copy while the page is unlocked.
- An agent cannot paste anything a password manager copied, even when the human wants it to.
- A login the key does not open is missing from the list with no word about it. See "When the key is missing or unreadable" in ADR 0073.
