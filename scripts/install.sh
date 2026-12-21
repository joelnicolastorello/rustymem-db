#!/bin/sh
# Installs the rustymem binary on macOS and Linux from the latest GitHub release.
#
# Usage: sh install.sh      (RUSTYMEM_INSTALL_DIR sets where to install; default ~/.local/bin)
# On macOS each keychain secret trusts only the binary that stored it (decision 0024), so the
# secrets move to the new build before it replaces the installed one. Private files live in
# ~/.local/state/rustymem-db (XDG_STATE_HOME, mode 700): receiver-rustymem (the exact build that
# receives the secrets, kept before any secret moves), install.pending (phase kept, moving,
# moved or installed, the hashes of the installed binary and the receiver, the install path),
# db-before-install-HASH.db (database copy made before the first move) and previous-rustymem.
# Running again resumes from the recorded phase with the kept receiver and skips the download;
# a missing or changed receiver stops it and names the record. Phases: move the secrets with
# the rekey script (nothing is replaced unless all moved); install the receiver in one rename
# and check its hash; run `cred handover --in-place` on every system when the build has it (it
# moves what a 0.8 build left in the shared keychain service); remove record and receiver.
set -eu

REPO="joelnicolastorello/rustymem-db"
BASE_URL="https://github.com/${REPO}/releases/latest/download"
INSTALL_DIR="${RUSTYMEM_INSTALL_DIR:-$HOME/.local/bin}"
BIN="rustymem"
DEST="${INSTALL_DIR}/${BIN}"
TMP_DIR=""
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/rustymem-db"
PREVIOUS="${STATE_DIR}/previous-rustymem"
RECEIVER="${STATE_DIR}/receiver-rustymem"
PENDING="${STATE_DIR}/install.pending"
REKEY="${STATE_DIR}/rekey-keychain-macos.sh"
PHASE=""
SOURCE_HASH=""
RECEIVER_HASH=""

# Prints one plain line to standard output.
say() {
  printf '%s\n' "$*"
}

# Prints one plain line to standard error.
warn() {
  printf '%s\n' "$*" >&2
}

# Removes the temporary directory on exit.
cleanup() {
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

# Maps the current OS and CPU to a release target triple.
detect_target() {
  os=$(uname -s)
  arch=$(uname -m)
  case "$os" in
    Darwin) os_part="apple-darwin" ;;
    Linux) os_part="unknown-linux-gnu" ;;
    *) return 1 ;;
  esac
  case "$arch" in
    arm64 | aarch64) arch_part="aarch64" ;;
    x86_64 | amd64) arch_part="x86_64" ;;
    *) return 1 ;;
  esac
  printf '%s-%s' "$arch_part" "$os_part"
}

# Downloads a URL to a file with curl or wget.
download() {
  url=$1
  out=$2
  if command -v curl >/dev/null 2>&1; then
    curl --fail --silent --show-error --location --output "$out" "$url"
  elif command -v wget >/dev/null 2>&1; then
    wget --quiet --output-document="$out" "$url"
  else
    warn "Neither curl nor wget is available."
    return 1
  fi
}

# Prints the sha256 hex digest of a file.
sha256_of() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  elif command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  else
    return 1
  fi
}

# Prints the value of a key of the install record.
record_get() {
  sed -n "s/^$1=//p" "$PENDING" | head -n 1
}

# Writes the install record with a new phase, in one rename.
set_phase() {
  record=$(mktemp "${STATE_DIR}/install.pending.XXXXXX") || return 1
  printf 'phase=%s\nsource=%s\nreceiver=%s\ndest=%s\n' "$1" "$SOURCE_HASH" "$RECEIVER_HASH" "$DEST" >"$record" &&
    mv -f "$record" "$PENDING" || {
    rm -f "$record"
    return 1
  }
  PHASE=$1
}

# Prints where the copy of the database lives.
backup_path() {
  printf '%s/db-before-install-%s.db' "$STATE_DIR" "$(printf '%s' "$RECEIVER_HASH" | cut -c 1-12)"
}

# On macOS, keeps the exact receiver of the secrets and records the install before anything moves.
keep_receiver() {
  new_binary=$1
  umask 077
  mkdir -p "$STATE_DIR" && chmod 700 "$STATE_DIR" || return 1
  rm -f "$RECEIVER"
  cp -p "$new_binary" "$RECEIVER" || return 1
  RECEIVER_HASH=$(sha256_of "$RECEIVER") || return 1
  if [ "$RECEIVER_HASH" != "$(sha256_of "$new_binary")" ]; then
    warn "Error: the kept copy at ${RECEIVER} differs from the download; not installing."
    return 1
  fi
  # The rekey script of this release, or none when it has none.
  if [ -f "${TMP_DIR}/extract/rekey-keychain-macos.sh" ]; then
    cp "${TMP_DIR}/extract/rekey-keychain-macos.sh" "$REKEY" || return 1
  else
    rm -f "$REKEY"
  fi
  if [ -x "$DEST" ]; then
    SOURCE_HASH=$(sha256_of "$DEST") || return 1
    set_phase kept
  else
    SOURCE_HASH=none
    set_phase moved
  fi
}

# On macOS, takes up an unfinished install from its record; returns 1 when there is none and 2
# when the record cannot be trusted.
resume_pending() {
  [ -f "$PENDING" ] || return 1
  PHASE=$(record_get phase)
  SOURCE_HASH=$(record_get source)
  RECEIVER_HASH=$(record_get receiver)
  record_dest=$(record_get dest)
  if [ "$record_dest" != "$DEST" ]; then
    warn "Error: the record ${PENDING} belongs to an install at ${record_dest}, not ${DEST}; finish that one or remove the record."
    return 2
  fi
  if [ -z "$RECEIVER_HASH" ] || [ ! -f "$RECEIVER" ] || [ "$(sha256_of "$RECEIVER")" != "$RECEIVER_HASH" ]; then
    warn "Error: the receiver kept at ${RECEIVER} is missing or changed; see the record ${PENDING}."
    return 2
  fi
  case $PHASE in
    kept | moving)
      if [ "$SOURCE_HASH" != none ] && { [ ! -x "$DEST" ] || [ "$(sha256_of "$DEST")" != "$SOURCE_HASH" ]; }; then
        warn "Error: the installed binary at ${DEST} is not the one in the record ${PENDING}."
        return 2
      fi
      ;;
    moved | installed) ;;
    *)
      warn "Error: the record ${PENDING} has an unknown phase."
      return 2
      ;;
  esac
  say "Resuming an unfinished install of the build kept at ${RECEIVER}."
}

# Copies the database before the first secret moves; a failure stops before anything moves.
backup_database() {
  backup=$(backup_path)
  if [ ! -e "$backup" ]; then
    if ! "$DEST" backup "$backup"; then
      rm -f "$backup"
      warn "Error: could not copy the database; nothing was moved."
      return 1
    fi
  fi
  say "Copy of the database: ${backup}"
}

# Moves the keychain secrets from the installed binary to the receiver before the rename: only
# the old binary, still in its place, may delete its keychain items (decision 0024).
move_secrets() {
  if [ ! -f "$REKEY" ]; then
    warn "This release has no rekey script; if secrets ask for a password, see the README."
    return 0
  fi
  say "Moving keychain secrets to the new binary."
  status=0
  sh "$REKEY" "$DEST" "$RECEIVER" || status=$?
  case $status in
    0) return 0 ;;
    7) warn "Error: some secrets are left; the installed binary was kept. Run the installer again to resume." ;;
    6) warn "Error: the move was refused (approval denied or seal check failed); nothing more was replaced. Run the installer again." ;;
    *) warn "Error: moving the secrets failed (exit code ${status}); the installed binary was kept." ;;
  esac
  return 1
}

# Keeps the installed binary, then replaces it with the receiver in one rename and checks it.
place_binary() {
  mkdir -p "$INSTALL_DIR" || return 1
  if [ -x "$DEST" ] && [ "$(sha256_of "$DEST")" != "$RECEIVER_HASH" ]; then
    cp -p "$DEST" "$PREVIOUS" || return 1
  fi
  install -m 755 "$RECEIVER" "${DEST}.new" && mv -f "${DEST}.new" "$DEST" || return 1
  [ "$(sha256_of "$DEST")" = "$RECEIVER_HASH" ]
}

# On macOS, runs the phases of the install from the recorded one.
run_phases() {
  if [ "$PHASE" = kept ] || [ "$PHASE" = moving ]; then
    backup_database || return 1
    set_phase moving || return 1
    move_secrets || return 1
    set_phase moved || return 1
  fi
  if [ "$PHASE" = moved ]; then
    if ! place_binary; then
      warn "Error: could not install the kept build at ${DEST}; run the installer again to finish."
      return 1
    fi
    set_phase installed || return 1
  fi
}

# Moves what a 0.8 build left in the shared keychain service into the database's own entries.
in_place_handover() {
  "$INSTALLED_PATH" cred handover --help 2>&1 | grep -q -- --in-place || return 0
  status=0
  report=$("$INSTALLED_PATH" cred handover --in-place 2>&1) || status=$?
  case $status in
    0) say "Secrets are in the database's own keychain entries." ;;
    7)
      warn "Some secrets are still in the shared service:"
      printf '%s\n' "$report" | grep '^pending ' >&2 || true
      warn "Run again later: rustymem cred handover --in-place"
      ;;
    *) warn "The in-place handover failed (exit code ${status}); run later: rustymem cred handover --in-place" ;;
  esac
}

# On macOS, removes the record and the receiver and says where the database copy is.
finish_install() {
  backup=$(backup_path)
  rm -f "$PENDING" "$RECEIVER"
  if [ -f "$backup" ]; then
    say "The database copy from before the install is at ${backup}."
  fi
}

# Downloads, verifies and extracts the release; returns 1 when no release is available and 2 when it is broken or tampered.
fetch_release() {
  target=$(detect_target) || {
    warn "Unsupported operating system or architecture: $(uname -s) $(uname -m)."
    return 1
  }
  asset="rustymem-${target}.tar.gz"
  say "Detected target ${target}."
  say "Downloading ${asset}."
  if ! download "${BASE_URL}/${asset}" "${TMP_DIR}/${asset}"; then
    warn "Could not download the release asset. No release may be published yet."
    return 1
  fi
  if ! download "${BASE_URL}/${asset}.sha256" "${TMP_DIR}/${asset}.sha256"; then
    warn "Could not download the checksum file."
    return 1
  fi
  say "Verifying the checksum."
  expected=$(cut -d ' ' -f 1 "${TMP_DIR}/${asset}.sha256" | tr -d '[:space:]' | tr 'A-F' 'a-f')
  actual=$(sha256_of "${TMP_DIR}/${asset}") || {
    warn "Error: neither shasum nor sha256sum is available, so the download cannot be verified."
    return 2
  }
  if [ -z "$expected" ]; then
    warn "Error: the checksum file is empty. The release is broken; not installing."
    return 2
  fi
  if [ "$expected" != "$actual" ]; then
    warn "Error: checksum mismatch. Expected ${expected}, got ${actual}. The release may be tampered with; not installing."
    return 2
  fi
  say "Checksum is correct."
  mkdir -p "${TMP_DIR}/extract"
  tar -xzf "${TMP_DIR}/${asset}" -C "${TMP_DIR}/extract" || {
    warn "Error: could not extract the archive. The release is broken; not installing."
    return 2
  }
  if [ ! -f "${TMP_DIR}/extract/${BIN}" ]; then
    warn "Error: the archive does not contain the ${BIN} binary. The release is broken; not installing."
    return 2
  fi
}

# Replaces the binary with one rename (Linux): macOS goes through the phases instead.
# Installs the release binary in one rename, where no keychain ties secrets to it.
install_plain() {
  install -m 755 "${TMP_DIR}/extract/${BIN}" "${DEST}.new" &&
    mv -f "${DEST}.new" "$DEST" || {
    warn "Error: could not write to ${INSTALL_DIR}."
    return 1
  }
}

# Installs the release binary; returns 1 when no release is available and 2 when it is broken or tampered.
install_release() {
  mac=0
  [ "$(uname -s)" = Darwin ] && mac=1
  resumed=0
  if [ "$mac" -eq 1 ]; then
    status=0
    resume_pending || status=$?
    [ "$status" -ne 2 ] || return 2
    [ "$status" -ne 0 ] || resumed=1
  fi
  if [ "$resumed" -eq 0 ]; then
    status=0
    fetch_release || status=$?
    [ "$status" -eq 0 ] || return "$status"
    mkdir -p "$INSTALL_DIR" || return 2
    if [ "$mac" -eq 1 ]; then
      keep_receiver "${TMP_DIR}/extract/${BIN}" || return 2
    fi
  fi
  if [ "$mac" -eq 1 ]; then
    run_phases || return 2
  else
    install_plain || return 2
  fi
  INSTALLED_PATH="$DEST"
  # A running agent keeps the old code until it restarts (scripts/agent-service.sh).
  if [ -f "$HOME/Library/LaunchAgents/io.github.rustymem.agent.plist" ]; then
    launchctl kickstart -k "gui/$(id -u)/io.github.rustymem.agent" 2>/dev/null || true
  elif command -v systemctl >/dev/null 2>&1 && systemctl --user is-enabled rustymem-agent.service >/dev/null 2>&1; then
    systemctl --user restart rustymem-agent.service 2>/dev/null || true
  fi
  in_place_handover
  if [ "$mac" -eq 1 ]; then
    finish_install
  fi
}

# Builds and installs from source with cargo when no release could be downloaded.
install_with_cargo() {
  if ! command -v cargo >/dev/null 2>&1; then
    warn "Cargo was not found, so the source fallback is not possible."
    warn "Install Rust from https://rustup.rs and run this script again, or wait for a published release."
    warn "Manual command: cargo install --locked --git https://github.com/${REPO} rustymem-db"
    return 1
  fi
  say "Falling back to cargo install from source. This can take several minutes."
  cargo install --locked --git "https://github.com/${REPO}" rustymem-db
  cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
  INSTALLED_PATH="${cargo_bin}/${BIN}"
  INSTALL_DIR="$cargo_bin"
}

# Warns when the install directory is not in PATH.
check_path() {
  case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
      warn "Warning: ${INSTALL_DIR} is not in your PATH."
      warn "Add this line to your shell profile: export PATH=\"${INSTALL_DIR}:\$PATH\""
      ;;
  esac
}

# Runs the installer end to end.
main() {
  INSTALLED_PATH=""
  TMP_DIR=$(mktemp -d 2>/dev/null || mktemp -d -t rustymem)
  trap cleanup EXIT INT TERM

  # Falls back to cargo only when no release is available; a broken release stops here.
  status=0
  install_release || status=$?
  if [ "$status" -eq 1 ]; then
    say "No release is available."
    install_with_cargo || exit 1
  elif [ "$status" -ne 0 ]; then
    exit 1
  fi

  say "Installed rustymem at ${INSTALLED_PATH}."
  check_path
  say "Next steps."
  say "Step 1: claude plugin marketplace add joelnicolastorello/rustymem-db"
  say "Step 2: claude plugin install rustymem-db@rustymem-db"
  say "Step 3: rustymem cred seal (asks you once; seals your security settings, and again after each update)"
}

main "$@"
