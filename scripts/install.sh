#!/bin/sh
# Installs the rustymem binary on macOS and Linux from the latest GitHub release.
set -eu

REPO="joelnicolastorello/rustymem-db"
BASE_URL="https://github.com/${REPO}/releases/latest/download"
INSTALL_DIR="${RUSTYMEM_INSTALL_DIR:-$HOME/.local/bin}"
BIN="rustymem"
TMP_DIR=""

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

# Installs the release binary; returns 1 when no release is available and 2 when it is broken or tampered.
install_release() {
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
  mkdir -p "$INSTALL_DIR"
  install -m 755 "${TMP_DIR}/extract/${BIN}" "${INSTALL_DIR}/${BIN}" || {
    warn "Error: could not write to ${INSTALL_DIR}."
    return 2
  }
  INSTALLED_PATH="${INSTALL_DIR}/${BIN}"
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
}

main "$@"
