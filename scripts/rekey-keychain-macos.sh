#!/bin/sh
# rekey-keychain-macos: moves the keychain secrets of rustymem-db from one binary to another.
#
# On macOS each keychain item trusts only the exact binary that created it; a locally built
# binary is identified by the hash of its code, so a rebuilt one would get a password prompt for
# every secret. This script reads each secret with the old binary, deletes its item, stores it
# again with the new binary and checks it, so the new binary reads them without prompts.
# Builds signed by the same Apple team share their items, so between them there is nothing to do.
#
# Usage: sh scripts/rekey-keychain-macos.sh OLD_BINARY NEW_BINARY
#   OLD_BINARY  the binary that saved the secrets; keep a copy before installing a new build.
#   NEW_BINARY  the binary that will read them from now on.
# Credential names come from the database that NEW_BINARY opens (RUSTYMEM_DB applies). That
# database is only read; the work uses two throwaway databases. Secrets are never printed, never
# passed as command arguments and never written to disk.
#
# Each secret moves as one step that signals cannot cut; Ctrl-C stops after the current one.
# Moved names are listed in ~/.local/state/rustymem-db, so running the script again goes on
# where it stopped. If OLD_BINARY is not the build that saved the secrets, macOS asks for the
# keychain password at the first one: press Ctrl-C and pass the right binary.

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

# Moves one secret; a credential without one, or already moved, is skipped.
rekey_one() {
    name=$1
    if grep -qxF -- "$name" "$DONE"; then
        already=$((already + 1))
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
    OLD=$1
    NEW=$2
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
    names=$("$NEW" cred list | sed -n 's/^\* cred \([^ ]*\) .*/\1/p')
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
}

main "$@"
