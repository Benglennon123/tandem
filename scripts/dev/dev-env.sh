#!/usr/bin/env bash
# Gives this checkout its own tandem state, so builds from different worktrees
# run side by side and never touch the profile of the tandem you browse with.
#
# Source it: `source scripts/dev/dev-env.sh`. It exports:
#   TANDEM_DEV_DIR    this checkout's state, under ~/Library/Application Support/tandem/dev
#   TANDEM_PROFILE    cookies, settings and session, inside TANDEM_DEV_DIR
#   TANDEM_CEF_CACHE  CEF's own profile, inside TANDEM_DEV_DIR
#   TANDEM_SOCKET     the MCP socket, in /tmp. Unix socket paths must stay short
#   TANDEM_APP_NAME   the name the Dock and Cmd+Tab show: "tandem · <branch>"
#   TANDEM_APP_ICON   the badged dev icon, so a dev build is told apart in the Dock
#   TANDEM_BUNDLE_ID  a bundle id of its own, so macOS keeps the builds apart
#
# bundle-shell-macos.sh also writes the three paths into the bundle, so the build keeps
# them when macOS reopens it by itself.
#
# A new checkout starts signed in wherever your everyday tandem is (seed-dev-profile.sh).
# Set TANDEM_DEV_FRESH=1 to start signed out instead.
# Set TANDEM_DEV_SHARED=1 to keep the defaults and use your everyday profile.
# Values you already exported win.

if [[ "${TANDEM_DEV_SHARED:-}" == 1 ]]; then
  return 0 2>/dev/null || exit 0
fi

_tandem_root="$(git rev-parse --show-toplevel)"
_tandem_name="$(basename "$_tandem_root")"
_tandem_hash="$(printf '%s' "$_tandem_root" | shasum | cut -c1-10)"

export TANDEM_DEV_DIR="${TANDEM_DEV_DIR:-$HOME/Library/Application Support/tandem/dev/$_tandem_name}"
export TANDEM_PROFILE="${TANDEM_PROFILE:-$TANDEM_DEV_DIR/profile}"
export TANDEM_CEF_CACHE="${TANDEM_CEF_CACHE:-$TANDEM_DEV_DIR/cef}"
export TANDEM_SOCKET="${TANDEM_SOCKET:-/tmp/tandem-dev-$_tandem_hash.sock}"
_tandem_branch="$(git rev-parse --abbrev-ref HEAD)"
export TANDEM_APP_NAME="${TANDEM_APP_NAME:-tandem · ${_tandem_branch#t3/}}"
# The everyday app keeps the plain icon. A dev build gets the badged one, so the two
# sit apart in the Dock even before you read the name.
export TANDEM_APP_ICON="${TANDEM_APP_ICON:-AppIconDev}"
export TANDEM_BUNDLE_ID="${TANDEM_BUNDLE_ID:-com.tandem-browser.tandem.dev.$_tandem_hash}"
mkdir -p "$TANDEM_DEV_DIR"
# Best effort: a failed copy only means signing in again.
"$_tandem_root/scripts/dev/seed-dev-profile.sh" "$TANDEM_CEF_CACHE" || true
# Lets the cleanup script find the checkout this state belongs to.
printf '%s\n' "$_tandem_root" > "$TANDEM_DEV_DIR/checkout"
unset _tandem_root _tandem_name _tandem_hash _tandem_branch
