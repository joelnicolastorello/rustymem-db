# 0003 Secrets in the system keychain

Secrets never enter the database, so copying or exporting it leaks nothing. The `keyring` crate
covers macOS, Windows and Linux Secret Service. Headless Linux has no store; metadata is still
saved and the user is told. Advisories RUSTSEC-2026-0370/0371/0372 (zbus crates merged into
zbus 6) are ignored in `deny.toml` until keyring moves on; they are not vulnerabilities.
