#!/bin/sh
# rekey-keychain-macos: moves the keychain secrets of rustymem-db from one binary to another.
#
# On macOS each keychain item trusts only the binary that created it: an ad-hoc signed build by
# the hash of its code, so a new build would get a password prompt for every secret (decision
# 0024). This script moves each secret to the new build, which then owns it. Only the old binary
# may delete its items, and only from the place it was installed, so run it before replacing
# that binary (the install scripts do).
#
# Usage: sh scripts/rekey-keychain-macos.sh OLD_BINARY NEW_BINARY
#   OLD_BINARY  the installed binary, still in its place.
#   NEW_BINARY  the build that will read the secrets from now on (any path; its code counts).
# Which path runs depends on the old build:
#   - With `cred handover --in-place` (0.9 and later): `cred handover --to NEW`, one approval
#     (Touch ID or the login password), resumable per secret. Nothing else is tried.
#   - 0.7.0 to 0.8.x (`cred handover` without `--in-place`): the same command, then each secret it
#     left moves one by one with `cred exec --stdin` on the original database (no copy: a copy
#     carries the seal of another path). The new build stores it under a temporary name in a
#     scratch database, the old build deletes its item, and the new build stores the secret again
#     in the shared service through the 0.8 receiver path. Credentials bound to their host are
#     listed so they can be freed with `cred bind NAME off`.
#   - 0.5.0 to 0.6.x (no handover): the one-by-one path alone.
#   - Older builds are refused: install 0.8.2 first.
# Secrets are never printed to the screen, passed as command arguments or written to disk.
#
# Each secret moves as one step that signals cannot cut; Ctrl-C stops after the current one.
# Exit codes: 0 everything moved (or nothing to do), 6 the old build refused (approval denied or
# seal check failed), 7 some secrets are left (one `pending NAME` line each; running again
# resumes and what moved stays moved), 1 any other failure.
set -eu

# Prints one progress line.
say() {
    printf '%s\n' "$*"
}

# Prints an error and stops.
fail() {
    printf 'rekey: %s\n' "$*" >&2
    exit 1
}

# Prints the code directory hash of a binary.
cdhash_of() {
    codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p'
}

# Prints the team identifier of a binary, or nothing when it has none (ad-hoc or unsigned).
team_of() {
    codesign -dvvv "$1" 2>&1 | sed -n 's/^TeamIdentifier=//p' | grep -v '^not set$' || true
}

# Removes the scratch folder on exit, unless it still holds a secret.
finish() {
    [ "$KEEP_WORK" -eq 1 ] || rm -rf "$WORK"
}

# Moves one secret with `cred exec --stdin`. Only the old build may delete its item, so: the old
# build hands the secret to the new one under a temporary name, deletes its own item, and the new
# build stores it again in the shared service under the real name.
exec_one() {
    # A short name of this run only; it lives in the scratch database's own namespace.
    serial=$((serial + 1))
    temp="rekey-tmp-$$-$serial"
    status=0
    "$OLD" cred exec "$1" --stdin -- "$NEW" --db "$NEW_DB" cred add "$temp" \
        --secret-stdin >/dev/null 2>"$WORK/err" || status=$?
    case $status in
    0) ;;
    3)
        # The handover said this one has a secret; finding none is not "nothing to move".
        if printf '%s\n' "$left" | grep -qxF -- "$1"; then
            fail "the old build no longer has the secret of $1, which the handover left with it."
        fi
        without=$((without + 1))
        return 0
        ;;
    6)
        if grep -q 'bound to its host' "$WORK/err"; then
            bound="$bound $1"
        else
            refused="$refused $1"
        fi
        return 0
        ;;
    *) fail "could not move the secret of $1 (exit code $status)." ;;
    esac
    # Only the keychain item goes, never the credential's row: `cred rm` of the old build would
    # delete the row too. macOS may refuse the old build itself, but any program may delete an
    # item, so the system tool does it.
    security delete-generic-password -s rustymem-db -a "$1" >/dev/null 2>&1 || {
        KEEP_WORK=1
        fail "the old item of $1 could not be deleted; the new build holds it as $temp in $NEW_DB."
    }
    mkdir "$WORK/s$serial"
    "$NEW" --db "$NEW_DB" cred exec "$temp" --stdin -- "$NEW" --db "$WORK/s$serial/handover.db" \
        cred add "$1" --secret-stdin >/dev/null 2>&1 || {
        KEEP_WORK=1
        fail "the new build could not store $1; it still holds it as $temp in $NEW_DB."
    }
    "$NEW" --db "$NEW_DB" cred rm "$temp" >/dev/null 2>&1 || true
    moved=$((moved + 1))
}

# Moves one secret with the signals held off, so nothing cuts it half way.
rekey_one() {
    trap '' INT TERM HUP
    exec_one "$1"
    trap 'stop=1' INT TERM HUP
}

# Checks the arguments and both binaries.
check_binaries() {
    [ "$(uname -s)" = Darwin ] || fail "this script is only for macOS."
    [ $# -eq 2 ] || fail "usage: sh $0 OLD_BINARY NEW_BINARY"
    [ -x "$1" ] || fail "not an executable file: $1"
    [ -x "$2" ] || fail "not an executable file: $2"
    old_hash=$(cdhash_of "$1")
    new_hash=$(cdhash_of "$2")
    [ -n "$old_hash" ] && [ -n "$new_hash" ] || fail "could not read the code hash of both binaries."
    if [ "$old_hash" = "$new_hash" ]; then
        say "Both binaries are the same build; nothing to do."
        exit 0
    fi
    old_team=$(team_of "$1")
    if [ -n "$old_team" ] && [ "$old_team" = "$(team_of "$2")" ]; then
        say "Both binaries are signed by team $old_team, which owns the keychain items; nothing to do."
        exit 0
    fi
}

# Hands everything over with a build that has `--in-place` (0.9 and later) and ends the script.
handover_current() {
    status=0
    report=$("$OLD" cred handover --to "$NEW" 2>&1) || status=$?
    say "$report"
    case $status in
    0) exit 0 ;;
    7)
        say "Some secrets are left; run this again to resume (what moved stays moved)."
        exit 7
        ;;
    6)
        say "The old build refused: the approval was denied or the seal check failed."
        say "Approve when asked; if it keeps failing run: $OLD doctor"
        exit 6
        ;;
    *) fail "the old build did not hand the secrets over (exit code $status)." ;;
    esac
}

# Runs the 0.7 to 0.8.x handover, which takes what macOS lets it, and sets $left to the rest.
# Up to 0.8.2 a partial handover exits 0 and says "not taken" on standard output (read from the
# text, for those builds only); a build that exits 7 lists each secret left as `pending NAME`.
handover_legacy() {
    status=0
    report=$("$OLD" cred handover --to "$NEW" 2>&1) || status=$?
    say "$report"
    case $status in
    0)
        case $report in
        *"not taken"*)
            left=$(printf '%s\n' "$report" | sed -n 's/.*still with this one: \(.*\); run .*/\1/p' | tr -d ',')
            ;;
        *) exit 0 ;;
        esac
        ;;
    7) left=$(printf '%s\n' "$report" | sed -n 's/^pending \([^ ]*\)$/\1/p') ;;
    *) fail "the old build did not hand the secrets over." ;;
    esac
    [ -n "$left" ] || fail "could not read which secrets the handover left behind."
    say "Moving the rest one by one (with approvals on, each one asks)."
}

# Lists the secrets still left with the old build and ends with exit code 7.
report_left() {
    [ -n "$bound$refused" ] || return 0
    [ -z "$bound" ] || say "Bound to their host:$bound. Free each with: $OLD cred bind NAME off"
    [ -z "$refused" ] || say "Refused:$refused. Approve when asked; if it keeps failing run: $OLD doctor (the seal check)."
    say "Run this again to move the rest; what moved stays moved."
    for pending in $bound $refused; do
        say "pending $pending"
    done
    exit 7
}

# Moves every secret, then reports the counts.
main() {
    check_binaries "$@"
    left=''
    OLD=$1
    NEW=$2
    # From 0.7.0 the old build hands over what it can after one approval (decision 0024); macOS
    # may refuse the old build the deletion of some items, which stay with it (seen on
    # 2026-12-19, 0.7.0 to 0.8.0).
    if "$OLD" cred handover --help >/dev/null 2>&1; then
        if "$OLD" cred handover --help 2>&1 | grep -q -- --in-place; then
            handover_current
        fi
        handover_legacy
    fi
    "$OLD" cred exec --help 2>/dev/null | grep -q -- '--stdin' ||
        fail "this build is too old; install 0.8.2 first."
    umask 077
    WORK=$(mktemp -d)
    KEEP_WORK=0
    trap finish EXIT
    trap 'stop=1' INT TERM HUP
    NEW_DB="$WORK/new.db"
    names=${left:-$("$OLD" cred list | sed -n 's/^\* cred \([^ ]*\) .*/\1/p')}
    bound=''
    refused=''
    serial=0
    moved=0
    without=0
    stop=0
    for name in $names; do
        [ "$stop" -eq 0 ] || fail "stopped after moving $moved secrets; run again to finish."
        rekey_one "$name"
    done
    say "Done: $moved secrets moved, $without credentials without a secret."
    report_left
}

main "$@"
