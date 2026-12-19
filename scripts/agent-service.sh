#!/bin/sh
# agent-service: starts `rustymem agent` at login and keeps it running (decision 0023).
#
# macOS: a launchd agent in ~/Library/LaunchAgents, in the session of the person logged in, so
# Touch ID approvals keep working. Linux: a systemd user service. Windows has no agent.
#
# Usage: sh scripts/agent-service.sh install|remove|restart|status
#   RUSTYMEM_BIN  the rustymem binary; by default the one on PATH.
# The agent serves the default database and socket; logs go to ~/Library/Logs/rustymem-agent.log
# on macOS and to the journal on Linux.

set -eu

LABEL=io.github.rustymem.agent
UNIT=rustymem-agent.service

# Prints one progress line.
say() {
    printf '%s\n' "$*"
}

# Prints an error and stops.
fail() {
    printf 'agent-service: %s\n' "$*" >&2
    exit 1
}

# The absolute path of the rustymem binary.
binary() {
    found=${RUSTYMEM_BIN:-$(command -v rustymem || true)}
    [ -n "$found" ] && [ -x "$found" ] || fail "rustymem not found; install it or set RUSTYMEM_BIN."
    (cd "$(dirname -- "$found")" && printf '%s/%s' "$(pwd -P)" "$(basename -- "$found")")
}

# Writes and loads the launchd agent.
mac_install() {
    plist="$HOME/Library/LaunchAgents/$LABEL.plist"
    mkdir -p "$HOME/Library/LaunchAgents" "$HOME/Library/Logs"
    cat >"$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>$LABEL</string>
    <key>ProgramArguments</key>
    <array>
        <string>$1</string>
        <string>agent</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>StandardErrorPath</key>
    <string>$HOME/Library/Logs/rustymem-agent.log</string>
</dict>
</plist>
PLIST
    launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
    launchctl bootstrap "gui/$(id -u)" "$plist"
    say "rustymem agent starts at login (launchd: $LABEL)."
}

# Unloads and deletes the launchd agent.
mac_remove() {
    launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
    rm -f "$HOME/Library/LaunchAgents/$LABEL.plist"
    say "rustymem agent no longer starts at login."
}

# Writes and starts the systemd user service.
linux_install() {
    folder="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
    mkdir -p "$folder"
    cat >"$folder/$UNIT" <<UNITFILE
[Unit]
Description=rustymem agent for sandboxed assistants

[Service]
ExecStart=$1 agent
Restart=always
RestartSec=2

[Install]
WantedBy=default.target
UNITFILE
    systemctl --user daemon-reload
    systemctl --user enable --now "$UNIT"
    say "rustymem agent starts at login (systemd --user: $UNIT)."
}

# Stops and deletes the systemd user service.
linux_remove() {
    systemctl --user disable --now "$UNIT" 2>/dev/null || true
    rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/$UNIT"
    systemctl --user daemon-reload
    say "rustymem agent no longer starts at login."
}

# Runs the asked action for this system.
main() {
    action=${1:-}
    system=$(uname -s)
    case "$system:$action" in
    Darwin:install) mac_install "$(binary)" ;;
    Darwin:remove) mac_remove ;;
    Darwin:restart) launchctl kickstart -k "gui/$(id -u)/$LABEL" ;;
    Darwin:status) launchctl print "gui/$(id -u)/$LABEL" | grep -E '^[[:space:]](state|pid|program) = ' ;;
    Linux:install) linux_install "$(binary)" ;;
    Linux:remove) linux_remove ;;
    Linux:restart) systemctl --user restart "$UNIT" ;;
    Linux:status) systemctl --user --no-pager status "$UNIT" | head -n 3 ;;
    *:install | *:remove | *:restart | *:status) fail "only macOS and Linux have the agent." ;;
    *) fail "usage: sh $0 install|remove|restart|status" ;;
    esac
}

main "$@"
