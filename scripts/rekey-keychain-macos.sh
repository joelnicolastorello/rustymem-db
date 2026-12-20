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
# From 0.7.0 the old build does it with `cred handover`, after one approval (Touch ID or the
# login password). From 0.5.0 to 0.6.x it uses `cred exec --stdin` with a copy of the database
# (bound credentials are refused and listed); older builds print each secret into the script.
# Secrets are never printed to the screen, passed as command arguments or written to disk.
#
# Each secret moves as one step that signals cannot cut; Ctrl-C stops after the current one.
# Moved names are listed in ~/.local/state/rustymem-db, so running the script again goes on
# where it stopped.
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

# Prints the secret of a credential followed by "x", so trailing line breaks survive capture.
reveal() {
    "$1" --db "$2" cred show "$3" --reveal && printf x
}

# Whether the new binary reads back exactly what the old one revealed.
same_secret() {
    check=$(reveal "$NEW" "$NEW_DB" "$1") || return 1
    [ "$check" = "$2" ]
}

# Puts a secret back under the old binary after a failed move.
restore() {
    "$NEW" --db "$NEW_DB" cred rm "$1" >/dev/null 2>&1 || true
    printf '%s' "${2%x}" | "$OLD" --db "$OLD_DB" cred add "$1" --secret-stdin >/dev/null ||
        fail "could not put back the secret of $1; it was read but not stored again."
}

# Deletes the old item, with the new binary first because macOS can refuse the old one, and
# stores the secret with the new binary; puts it back on failure.
move_secret() {
    "$NEW" --db "$NEW_DB" cred add "$1" >/dev/null 2>&1 || true
    if ! "$NEW" --db "$NEW_DB" cred rm "$1" >/dev/null 2>&1; then
        "$OLD" --db "$OLD_DB" cred rm "$1" >/dev/null ||
            fail "could not delete the old keychain item of $1; nothing was changed."
    fi
    if printf '%s' "${2%x}" | "$NEW" --db "$NEW_DB" cred add "$1" --secret-stdin >/dev/null &&
        same_secret "$1" "$2"; then
        printf '%s\n' "$1" >>"$DONE"
        moved=$((moved + 1))
    else
        restore "$1" "$2"
        fail "the new binary could not store $1; the old item was put back."
    fi
}

# Moves one secret with `cred exec --stdin` (0.5.0 and 0.6.x, which print a secret only to a
# terminal). Only the old build may delete its item, so: the old build hands the secret to the
# new one under a temporary name, deletes its own item, and the new build stores it again under
# the real name.
exec_one() {
    temp="rekey-$1"
    status=0
    "$OLD" --db "$OLD_DB" cred exec "$1" --stdin -- "$NEW" --db "$NEW_DB" cred add "$temp" \
        --secret-stdin >/dev/null 2>&1 || status=$?
    case $status in
    0) ;;
    3)
        # The handover said this one has a secret; finding none is not "nothing to move".
        if printf '%s\n' $left | grep -qxF -- "$1"; then
            fail "the old build no longer has the secret of $1, which the handover left with it."
        fi
        without=$((without + 1))
        return 0
        ;;
    6)
        refused="$refused $1"
        return 0
        ;;
    *) fail "could not move the secret of $1 (exit code $status)." ;;
    esac
    # macOS may refuse the old build ("Invalid attempt to change the owner of this item"); any
    # program may delete an item, so the system tool does it then.
    "$OLD" --db "$OLD_DB" cred rm "$1" >/dev/null 2>&1 ||
        security delete-generic-password -s rustymem-db -a "$1" >/dev/null 2>&1 ||
        fail "the old item of $1 could not be deleted; the new build holds it as $temp."
    "$NEW" --db "$NEW_DB" cred exec "$temp" --stdin -- "$NEW" --db "$SPARE_DB" cred add "$1" \
        --secret-stdin >/dev/null 2>&1 ||
        fail "the new build could not store $1; it still holds it as $temp."
    "$NEW" --db "$NEW_DB" cred rm "$temp" >/dev/null 2>&1 || true
    printf '%s\n' "$1" >>"$DONE"
    moved=$((moved + 1))
}

# Moves one secret; a credential without one, or already moved, is skipped.
rekey_one() {
    name=$1
    if grep -qxF -- "$name" "$DONE"; then
        already=$((already + 1))
        return 0
    fi
    if [ "$MODE" = exec ]; then
        trap '' INT TERM HUP
        exec_one "$name"
        trap 'stop=1' INT TERM HUP
        return 0
    fi
    "$OLD" --db "$OLD_DB" cred add "$name" >/dev/null ||
        fail "could not prepare $name in the throwaway database."
    status=0
    secret=$(reveal "$OLD" "$OLD_DB" "$name") || status=$?
    if [ "$status" -eq 3 ]; then
        without=$((without + 1))
        return 0
    fi
    [ "$status" -eq 0 ] || fail "could not read the secret of $name with the old binary."
    trap '' INT TERM HUP
    move_secret "$name" "$secret"
    trap 'stop=1' INT TERM HUP
    secret=''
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

# Moves every secret, then reports the counts.
main() {
    check_binaries "$@"
    left=''
    OLD=$1
    NEW=$2
    # From 0.7.0 the old build hands everything over itself, after one approval (decision 0024).
    # If macOS refuses the old build the deletion, the handover leaves those secrets with it and
    # the move goes on one by one below (seen on 2026-12-19, 0.7.0 to 0.8.0).
    # Up to 0.8.2 a partial handover exits 0 and says "not taken" on standard output (read from
    # the text, for those builds only). From 0.9.0 it exits 7 and lists each secret left on a
    # line of its own, `pending NAME`; exit 7 without that list stops here, as does any other
    # failure.
    if "$OLD" cred handover --help >/dev/null 2>&1; then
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
    fi
    umask 077
    state="${XDG_STATE_HOME:-$HOME/.local/state}/rustymem-db"
    mkdir -p "$state"
    DONE="$state/rekey-$new_hash.done"
    touch "$DONE"
    WORK=$(mktemp -d)
    trap 'rm -rf "$WORK"' EXIT
    trap 'stop=1' INT TERM HUP
    OLD_DB="$WORK/old.db"
    NEW_DB="$WORK/new.db"
    MODE=reveal
    if "$OLD" cred exec --help 2>/dev/null | grep -q -- '--stdin'; then
        # The old build reads a copy of the database, which the new one has not upgraded yet.
        MODE=exec
        "$OLD" backup "$OLD_DB" >/dev/null || fail "the old build could not copy its database."
        cp "$OLD_DB" "$NEW_DB"
        SPARE_DB="$WORK/spare.db"
        names=${left:-$("$OLD" --db "$OLD_DB" cred list | sed -n 's/^\* cred \([^ ]*\) .*/\1/p')}
    else
        names=$("$NEW" cred list | sed -n 's/^\* cred \([^ ]*\) .*/\1/p')
    fi
    refused=''
    moved=0
    already=0
    without=0
    stop=0
    for name in $names; do
        [ "$stop" -eq 0 ] || fail "stopped after moving $moved secrets; run again to finish."
        rekey_one "$name"
    done
    rm -f "$DONE"
    say "Done: $moved secrets moved, $already moved before, $without credentials without a secret."
    if [ -n "$refused" ]; then
        say "Not moved (bound to their host, or refused):$refused. Free each with the old build"
        say "(cred bind NAME off) and run this again, or store it again with the new one."
        exit 1
    fi
}

main "$@"
