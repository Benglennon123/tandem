#!/usr/bin/env bash
# Keeps the main checkout's build current, so new worktrees seed from a fresh base
# (scripts/dev/seed-target.sh). Runs `just warm-base` through a launchd agent, outside the
# process that pulled, so the build survives that process exiting. Low priority, no window,
# no focus. The post-merge hook starts it after each pull, and it checks every 15 minutes.
# It builds only when main's HEAD differs from the last base it built, and waits while the
# disk has under 20 GB free, since a rebuild can take several.
#
# Usage: scripts/dev/auto-warm.sh [install|uninstall|start|status|run]
#   install    install or refresh the agent. `just setup` runs this, and so does the
#              post-merge hook when the agent is missing.
#   uninstall  remove it
#   start      ask launchd to run it now. Does nothing while a build is running, and the
#              running build checks HEAD again when it ends.
#   status     say whether it is installed, and show its last log lines
#   run        what the agent runs: build the base until it matches HEAD
# Log: ~/Library/Logs/tandem/warm-base.log
set -euo pipefail

label=com.tandem-browser.warm-base
plist="$HOME/Library/LaunchAgents/$label.plist"
log="$HOME/Library/Logs/tandem/warm-base.log"
domain="gui/$(id -u)"
main="$(git worktree list --porcelain | sed -n '1s/^worktree //p')"

case "${1:-install}" in
  install)
    script="$main/scripts/dev/auto-warm.sh"
    [[ -x "$script" ]] || { echo "auto-warm: no $script yet" >&2; exit 1; }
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
    <string>run</string>
  </array>
  <key>WorkingDirectory</key><string>$main</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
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
    echo "auto-warm: rebuilds the main checkout after each pull. Log: $log" >&2
    ;;
  uninstall)
    launchctl bootout "$domain/$label" 2>/dev/null || true
    rm -f "$plist"
    echo "auto-warm: removed" >&2
    ;;
  start)
    launchctl kickstart "$domain/$label" >/dev/null 2>&1 || true
    ;;
  status)
    if launchctl print "$domain/$label" >/dev/null 2>&1; then
      echo "auto-warm: on, after each pull and every 15 minutes"
    else
      echo "auto-warm: off. Run just setup to turn it on."
    fi
    [[ -f "$log" ]] && tail -n 5 "$log"
    ;;
  run)
    cd "$main"
    stamp="$main/target/.warm-base-head"
    # A pull during a build moves HEAD, so build again until the base matches it.
    for _ in 1 2 3; do
      head="$(git rev-parse HEAD)"
      [[ -f "$stamp" && "$(cat "$stamp")" == "$head" ]] && exit 0
      free_gb="$(df -k "$main" | awk 'NR == 2 {print int($4 / 1048576)}')"
      if ((free_gb < 20)); then
        echo "$(date '+%Y-%m-%d %H:%M') waiting to warm ${head:0:8}, only $free_gb GB free"
        exit 0
      fi
      started=$(date +%s)
      echo "$(date '+%Y-%m-%d %H:%M') warming ${head:0:8}"
      # A failed build is logged and still stamped, so a broken main isn't retried every
      # 15 minutes. The next pull tries again.
      just warm-base
      mkdir -p "$main/target"
      echo "$head" >"$stamp"
      echo "$(date '+%Y-%m-%d %H:%M') warmed ${head:0:8} in $(( $(date +%s) - started )) s"
    done
    ;;
  *) echo "usage: scripts/dev/auto-warm.sh [install|uninstall|start|status|run]" >&2; exit 2 ;;
esac
