#!/usr/bin/env bash
# Carries your sign-ins into a new checkout's dev profile, so a new worktree starts
# signed in wherever your everyday tandem is.
#
# Usage: seed-dev-profile.sh <cef-cache>
#
# Does nothing when <cef-cache> already holds a profile. Otherwise it copies cookies and
# site storage from the everyday tandem's profile. Only sign-in state is copied: history,
# settings, tabs and caches stay this checkout's own, and the everyday profile is only read.
# tandem uses Chromium's mock keychain, so the copied cookies decrypt in a dev build.
# Agents drive dev builds, so they can reach those accounts too.
# Set TANDEM_DEV_FRESH=1 to start signed out.
set -euo pipefail

[[ "${TANDEM_DEV_FRESH:-}" == 1 ]] && exit 0
dest="${1:?usage: seed-dev-profile.sh <cef-cache>}"
[[ -e "$dest/Default" ]] && exit 0

src="$HOME/Library/Application Support/tandem/cef"
[[ -f "$src/Default/Cookies" && "$src" != "$dest" ]] || exit 0

mkdir -p "$dest/Default"
# The everyday tandem is likely running. A SQLite backup copies a consistent cookie
# store even mid-write, where a plain copy could catch it half written.
sqlite3 "file:$src/Default/Cookies?mode=ro" ".backup '$dest/Default/Cookies'"
# Sites keep sign-in tokens here too. APFS clones, so the copy is instant.
for part in "Local Storage" "IndexedDB"; do
  [[ -d "$src/Default/$part" ]] && cp -cR "$src/Default/$part" "$dest/Default/"
done
rm -f "$dest/Default/Local Storage/leveldb/LOCK" "$dest/Default/IndexedDB"/*/LOCK
echo "signed in from your everyday tandem. TANDEM_DEV_FRESH=1 starts signed out." >&2
