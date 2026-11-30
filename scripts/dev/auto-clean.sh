#!/usr/bin/env bash
# Runs scripts/dev/clean-stale.sh every 15 minutes in the background, through a launchd agent,
# so parallel worktrees never fill the disk. It runs the main checkout's copy of the
# script, so a pull there updates it. Low priority, no window, no focus.
#
# Usage: scripts/dev/auto-clean.sh [install|uninstall|status]
#   install    install or refresh the agent. `just setup` runs this, and so does the
#              post-checkout hook when the agent is missing.
#   uninstall  remove it
#   status     say whether it is installed, and show its last log lines
# Log: ~/Library/Logs/tandem/clean-stale.log
set -euo pipefail

label=com.tandem-browser.clean-stale
plist="$HOME/Library/LaunchAgents/$label.plist"
log="$HOME/Library/Logs/tandem/clean-stale.log"
domain="gui/$(id -u)"

case "${1:-install}" in
  install)
    main="$(git worktree list --porcelain | sed -n '1s/^worktree //p')"
    script="$main/scripts/dev/clean-stale.sh"
    [[ -x "$script" ]] || { echo "auto-clean: no $script yet" >&2; exit 1; }
    mkdir -p "$(dirname "$plist")" "$(dirname "$log")"
    cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/bash</string>
    <string>$script</string>
    <string>--yes</string>
    <string>--quiet</string>
  </array>
  <key>WorkingDirectory</key><string>$main</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
  </dict>
  <key>StartInterval</key><integer>900</integer>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>$log</string>
  <key>StandardErrorPath</key><string>$log</string>
</dict>
</plist>
EOF
    launchctl bootout "$domain/$label" 2>/dev/null || true
    launchctl bootstrap "$domain" "$plist"
    echo "auto-clean: frees idle worktree builds every 15 minutes. Log: $log" >&2
    ;;
  uninstall)
    launchctl bootout "$domain/$label" 2>/dev/null || true
    rm -f "$plist"
    echo "auto-clean: removed" >&2
    ;;
  status)
    if launchctl print "$domain/$label" >/dev/null 2>&1; then
      echo "auto-clean: on, every 15 minutes"
    else
      echo "auto-clean: off. Run just setup to turn it on."
    fi
    [[ -f "$log" ]] && tail -n 5 "$log"
    ;;
  *) echo "usage: scripts/dev/auto-clean.sh [install|uninstall|status]" >&2; exit 2 ;;
esac
