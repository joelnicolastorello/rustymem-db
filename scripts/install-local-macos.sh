#!/bin/sh
# install-local-macos: builds rustymem from this checkout, signs it and installs it on macOS.
#
# The keychain ties each secret to the identity of the binary that stored it. An ad-hoc signed
# build is identified by its code hash, so every new build would ask for the login password once
# per secret. A build signed with an Apple Development identity belongs to its team instead, and
# later builds signed by the same team read the secrets without prompts (decision 0011).
#
# Usage: sh scripts/install-local-macos.sh
#   RUSTYMEM_SIGN_IDENTITY  signing identity; by default the first "Apple Development" one.
#   RUSTYMEM_INSTALL_DIR    where to install; by default ~/.local/bin.
# The binary it replaces is kept in ~/.local/state/rustymem-db/previous-rustymem, and the
# secrets are moved to the new build with rekey-keychain-macos.sh when the identity changed.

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

# Prints the signing identity to use, or nothing when there is none.
find_identity() {
    if [ -n "${RUSTYMEM_SIGN_IDENTITY:-}" ]; then
        printf '%s' "$RUSTYMEM_SIGN_IDENTITY"
        return 0
    fi
    security find-identity -v -p codesigning |
        sed -n 's/^.*"\(Apple Development: [^"]*\)".*$/\1/p' | head -n 1
}

# Builds the release binary and signs it.
build_and_sign() {
    say "Building rustymem."
    cargo build --release --locked -p rustymem-db --manifest-path "$ROOT/Cargo.toml"
    say "Signing with $IDENTITY."
    # Hardened runtime: macOS ignores DYLD_INSERT_LIBRARIES and similar for it (decision 0022).
    codesign --force --sign "$IDENTITY" --identifier rustymem --options runtime "$BUILT"
    codesign --verify "$BUILT" || fail "the signature of the new build does not verify."
}

# Keeps the installed binary, then replaces it in one rename.
install_binary() {
    mkdir -p "$INSTALL_DIR" "$STATE"
    for unfinished in "$STATE"/rekey-*.done; do
        [ -e "$unfinished" ] || continue
        fail "an earlier secret move did not finish; run: sh $ROOT/scripts/rekey-keychain-macos.sh $PREVIOUS $DEST"
    done
    if [ -x "$DEST" ]; then
        cp -p "$DEST" "$PREVIOUS"
    fi
    install -m 755 "$BUILT" "$DEST.new"
    mv -f "$DEST.new" "$DEST"
    say "Installed $("$DEST" --version) at $DEST."
}

# Moves the secrets to the new build when they belong to another identity.
move_secrets() {
    [ -x "$PREVIOUS" ] || return 0
    if ! sh "$ROOT/scripts/rekey-keychain-macos.sh" "$PREVIOUS" "$DEST"; then
        say "The secrets were not all moved. Run again:"
        say "sh $ROOT/scripts/rekey-keychain-macos.sh $PREVIOUS $DEST"
        exit 1
    fi
}

# Runs the build, the install and the secret move.
main() {
    [ "$(uname -s)" = Darwin ] || fail "this script is only for macOS; use scripts/install.sh."
    ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
    IDENTITY=$(find_identity)
    [ -n "$IDENTITY" ] ||
        fail "no Apple Development identity; add your Apple account in Xcode or set RUSTYMEM_SIGN_IDENTITY."
    BUILT="$ROOT/target/release/rustymem"
    INSTALL_DIR="${RUSTYMEM_INSTALL_DIR:-$HOME/.local/bin}"
    DEST="$INSTALL_DIR/rustymem"
    STATE="${XDG_STATE_HOME:-$HOME/.local/state}/rustymem-db"
    PREVIOUS="$STATE/previous-rustymem"
    umask 077
    build_and_sign
    install_binary
    move_secrets
    "$DEST" doctor
}

main "$@"
