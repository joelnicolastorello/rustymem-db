#!/bin/sh
# install-local-macos: builds rustymem from this checkout, signs it and installs it on macOS.
#
# The keychain ties each secret to the binary that stored it. The build is signed ad-hoc, so the
# keychain knows it by its code hash and no other program gets the secrets without a prompt,
# not even one signed with your developer identity (decision 0024). The old build then hands
# every secret over to the new one, after one approval (Touch ID or the login password).
#
# Usage: sh scripts/install-local-macos.sh
#   RUSTYMEM_SIGN_IDENTITY  sign with this identity instead (weaker: every build of that
#                           identity, including one somebody else makes, reads the secrets).
#   RUSTYMEM_INSTALL_DIR    where to install; by default ~/.local/bin.
# Everything private is kept in ~/.local/state/rustymem-db (XDG_STATE_HOME, mode 700):
#   receiver-rustymem  the exact build that receives the secrets, copied before any secret moves
#                      (once a secret belongs to it, only that file reads it).
#   install.pending    the record of the unfinished install: phase (kept, moving, moved,
#                      installed), the hashes of the installed binary and of the receiver, and the
#                      install path. Running the installer again resumes from that phase with the
#                      kept receiver and skips the build; if the receiver is missing or changed it
#                      stops and names the record.
#   db-before-install-HASH.db  a copy of the database made before the first secret moves.
#   previous-rustymem  the binary that was replaced.
# Phases: the secrets move with rekey-keychain-macos.sh from the installed binary, still in its
# place (nothing is replaced unless every secret moved); then the receiver is installed in one
# rename and checked by hash; then `cred handover --in-place` (when the build has it) moves what
# a 0.8 build left in the shared keychain service, and `cred seal` asks once. The record and the
# receiver are removed at the end.

set -eu

# Prints one progress line.
say() {
    printf '%s\n' "$*"
}

# Prints one warning line.
warn() {
    printf 'install-local: %s\n' "$*" >&2
}

# Prints an error and stops.
fail() {
    printf 'install-local: %s\n' "$*" >&2
    exit 1
}

# Prints the signing identity to use: "-" (ad-hoc) unless one is set.
find_identity() {
    printf '%s' "${RUSTYMEM_SIGN_IDENTITY:--}"
}

# Prints the sha256 of a file.
sha_of() {
    shasum -a 256 "$1" | cut -d ' ' -f 1
}

# Prints the value of a key of the install record.
record_get() {
    sed -n "s/^$1=//p" "$PENDING" | head -n 1
}

# Writes the install record with a new phase, in one rename.
set_phase() {
    record=$(mktemp "$STATE/install.pending.XXXXXX")
    printf 'phase=%s\nsource=%s\nreceiver=%s\ndest=%s\n' "$1" "$SOURCE_HASH" "$RECEIVER_HASH" "$DEST" >"$record"
    mv -f "$record" "$PENDING"
    PHASE=$1
}

# Prints where the copy of the database lives.
backup_path() {
    printf '%s/db-before-install-%s.db' "$STATE" "$(printf '%s' "$RECEIVER_HASH" | cut -c 1-12)"
}

# Builds the release binary and signs it.
build_and_sign() {
    say "Building rustymem."
    cargo build --release --locked -p rustymem-db --manifest-path "$ROOT/Cargo.toml"
    if [ "$IDENTITY" = - ]; then
        say "Signing ad hoc."
    else
        say "Signing with $IDENTITY."
    fi
    # Hardened runtime: macOS ignores DYLD_INSERT_LIBRARIES and similar for it (decision 0022).
    codesign --force --sign "$IDENTITY" --identifier rustymem --options runtime "$BUILT"
    codesign --verify "$BUILT" || fail "the signature of the new build does not verify."
}

# Keeps the exact receiver of the secrets and records the install before anything moves.
keep_receiver() {
    rm -f "$RECEIVER"
    cp -p "$BUILT" "$RECEIVER" || fail "could not keep the new build at $RECEIVER."
    RECEIVER_HASH=$(sha_of "$RECEIVER")
    [ "$RECEIVER_HASH" = "$(sha_of "$BUILT")" ] || fail "the kept copy at $RECEIVER differs from the build."
    if [ -x "$DEST" ]; then
        SOURCE_HASH=$(sha_of "$DEST")
        set_phase kept
    else
        SOURCE_HASH=none
        set_phase moved
    fi
}

# Takes up an unfinished install from its record; fails when the record cannot be trusted.
resume_pending() {
    [ -f "$PENDING" ] || return 1
    PHASE=$(record_get phase)
    SOURCE_HASH=$(record_get source)
    RECEIVER_HASH=$(record_get receiver)
    record_dest=$(record_get dest)
    [ "$record_dest" = "$DEST" ] ||
        fail "the record $PENDING belongs to an install at $record_dest, not $DEST; finish that one or remove the record."
    if [ -z "$RECEIVER_HASH" ] || [ ! -f "$RECEIVER" ] || [ "$(sha_of "$RECEIVER")" != "$RECEIVER_HASH" ]; then
        fail "the receiver kept at $RECEIVER is missing or changed; see the record $PENDING."
    fi
    case $PHASE in
    kept | moving)
        if [ "$SOURCE_HASH" != none ] && { [ ! -x "$DEST" ] || [ "$(sha_of "$DEST")" != "$SOURCE_HASH" ]; }; then
            fail "the installed binary at $DEST is not the one in the record $PENDING."
        fi
        ;;
    moved | installed) ;;
    *) fail "the record $PENDING has an unknown phase." ;;
    esac
    say "Resuming an unfinished install of the build kept at $RECEIVER."
}

# Copies the database before the first secret moves; a failure stops before anything moves.
backup_database() {
    backup=$(backup_path)
    if [ ! -e "$backup" ]; then
        "$DEST" backup "$backup" || {
            rm -f "$backup"
            fail "could not copy the database; nothing was moved."
        }
    fi
    say "Copy of the database: $backup"
}

# Moves the secrets to the receiver before the rename: only the installed binary, still in its
# place, may delete its keychain items (decision 0024). Nothing is replaced if a move fails.
move_secrets() {
    status=0
    sh "$ROOT/scripts/rekey-keychain-macos.sh" "$DEST" "$RECEIVER" || status=$?
    case $status in
    0) ;;
    7) fail "some secrets are left; the installed binary was kept. Run the installer again to resume." ;;
    6) fail "the move was refused (approval denied or seal check failed); nothing more was replaced. Run the installer again." ;;
    *) fail "moving the secrets failed (exit code $status); the installed binary was kept." ;;
    esac
}

# Keeps the installed binary, then replaces it with the receiver in one rename and checks it.
place_binary() {
    mkdir -p "$INSTALL_DIR" || return 1
    if [ -x "$DEST" ] && [ "$(sha_of "$DEST")" != "$RECEIVER_HASH" ]; then
        cp -p "$DEST" "$PREVIOUS" || return 1
    fi
    install -m 755 "$RECEIVER" "$DEST.new" && mv -f "$DEST.new" "$DEST" || return 1
    [ "$(sha_of "$DEST")" = "$RECEIVER_HASH" ]
}

# Installs the receiver and restarts the agent.
install_binary() {
    place_binary || fail "could not install the kept build at $DEST; run the installer again to finish."
    say "Installed $("$DEST" --version) at $DEST."
    # A running agent keeps the old code until it restarts.
    if [ -f "$HOME/Library/LaunchAgents/io.github.rustymem.agent.plist" ]; then
        launchctl kickstart -k "gui/$(id -u)/io.github.rustymem.agent" && say "Restarted rustymem agent."
    fi
}

# Moves what a 0.8 build left in the shared keychain service into the database's own entries.
in_place_handover() {
    "$DEST" cred handover --help 2>&1 | grep -q -- --in-place || return 0
    status=0
    report=$("$DEST" cred handover --in-place 2>&1) || status=$?
    case $status in
    0) say "Secrets are in the database's own keychain entries." ;;
    7)
        warn "some secrets are still in the shared service:"
        printf '%s\n' "$report" | grep '^pending ' >&2 || true
        warn "run again later: rustymem cred handover --in-place"
        ;;
    *) warn "the in-place handover failed (exit code $status); run later: rustymem cred handover --in-place" ;;
    esac
}

# Runs the phases of the install from the recorded one.
run_phases() {
    if [ "$PHASE" = kept ] || [ "$PHASE" = moving ]; then
        backup_database
        set_phase moving
        move_secrets
        set_phase moved
    fi
    if [ "$PHASE" = moved ]; then
        install_binary
        set_phase installed
    fi
}

# Runs the build, the secret move and the install.
main() {
    [ "$(uname -s)" = Darwin ] || fail "this script is only for macOS; use scripts/install.sh."
    ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
    IDENTITY=$(find_identity)
    BUILT="$ROOT/target/release/rustymem"
    INSTALL_DIR="${RUSTYMEM_INSTALL_DIR:-$HOME/.local/bin}"
    DEST="$INSTALL_DIR/rustymem"
    STATE="${XDG_STATE_HOME:-$HOME/.local/state}/rustymem-db"
    PREVIOUS="$STATE/previous-rustymem"
    RECEIVER="$STATE/receiver-rustymem"
    PENDING="$STATE/install.pending"
    umask 077
    mkdir -p "$STATE"
    chmod 700 "$STATE"
    if ! resume_pending; then
        build_and_sign
        keep_receiver
    fi
    run_phases
    in_place_handover
    # The seal key belonged to the old build; the new one seals again after one approval.
    "$DEST" cred seal || say "Not sealed; run: $DEST cred seal"
    backup=$(backup_path)
    rm -f "$PENDING" "$RECEIVER"
    if [ -f "$backup" ]; then
        say "The database copy from before the install is at $backup."
    fi
    "$DEST" doctor
}

main "$@"
