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
# The secrets are moved to the new build with rekey-keychain-macos.sh before it replaces the
# installed one, which is kept in ~/.local/state/rustymem-db/previous-rustymem.

set -eu

# Prints one progress line.
say() {
    printf '%s\n' "$*"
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

# Keeps the installed binary, then replaces it in one rename.
install_binary() {
    mkdir -p "$INSTALL_DIR" "$STATE"
    if [ -x "$DEST" ]; then
        cp -p "$DEST" "$PREVIOUS"
    fi
    install -m 755 "$BUILT" "$DEST.new"
    mv -f "$DEST.new" "$DEST"
    say "Installed $("$DEST" --version) at $DEST."
    # A running agent keeps the old code until it restarts.
    if [ -f "$HOME/Library/LaunchAgents/io.github.rustymem.agent.plist" ]; then
        launchctl kickstart -k "gui/$(id -u)/io.github.rustymem.agent" && say "Restarted rustymem agent."
    fi
}

# Moves the secrets to the new build before the rename: only the installed binary, still in its
# place, may delete its keychain items (decision 0024). Nothing is replaced if a move fails.
move_secrets() {
    [ -x "$DEST" ] || return 0
    if ! sh "$ROOT/scripts/rekey-keychain-macos.sh" "$DEST" "$BUILT"; then
        say "The secrets were not all moved; the installed binary was kept. Run again:"
        say "sh $ROOT/scripts/rekey-keychain-macos.sh $DEST $BUILT"
        exit 1
    fi
}

# Runs the build, the install and the secret move.
main() {
    [ "$(uname -s)" = Darwin ] || fail "this script is only for macOS; use scripts/install.sh."
    ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
    IDENTITY=$(find_identity)
    BUILT="$ROOT/target/release/rustymem"
    INSTALL_DIR="${RUSTYMEM_INSTALL_DIR:-$HOME/.local/bin}"
    DEST="$INSTALL_DIR/rustymem"
    STATE="${XDG_STATE_HOME:-$HOME/.local/state}/rustymem-db"
    PREVIOUS="$STATE/previous-rustymem"
    umask 077
    build_and_sign
    move_secrets
    install_binary
    # The seal key belonged to the old build; the new one seals again after one approval.
    "$DEST" cred seal || say "Not sealed; run: $DEST cred seal"
    "$DEST" doctor
}

main "$@"
