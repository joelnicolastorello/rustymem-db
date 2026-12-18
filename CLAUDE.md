# rustymem-db

Rust workspace with Clean Architecture; everything in English (code, comments, docs) because it
is published.

- Layers: `crates/domain` → `application` → `infrastructure` / `presentation` → `bootstrap`
  (binary `rustymem`). The architecture tests enforce the direction.
- Gate: `sh scripts/verify.sh` must end with `9 passed, 0 failed, 0 skipped` before a commit.
- Auto-push (2026-12-17): `scripts/git-hooks/post-commit` pushes every commit to `origin`; enable once per clone with
  `git config core.hooksPath scripts/git-hooks` (`RUSTYMEM_NO_PUSH=1` skips it). The repository is public since 2026-12-17.
- After a round of builds: `cargo clean`.
- User texts live only in `crates/presentation/src/messages.rs` and its submodules (`messages/secrets.rs`);
  `messages.rs` is at the 400-line cap, so new texts go to a submodule.
- Secrets never go to the database, logs or export; only `cred show --reveal` prints one. Every secret
  that leaves the keychain passes `SecretGate` (approval when `reveal-confirm` is on, and a row in
  `secret_uses`, shown by `cred log`); see decision 0015.
- `sh scripts/benchmark-tokens.sh [binary]` gives the token table of the README.
- Plugin files are in `plugin/`; the marketplace entry is `.claude-plugin/marketplace.json`.
- Decisions are in `docs/decisions/`.

## Review of 2026-12-16 (fixed in 0.2.0)

Every finding of the review is fixed (merged into `main`); see `CHANGELOG.md` 0.2.0 and
decisions 0006 to 0009. What the fixes did not cover:

- `scripts/install.ps1` and the Windows and Linux keychains were not run; there is no machine to
  test them here.
- The autosave rule reads shell commands word by word, so text that only looks like a save (for
  example a heredoc line starting with `rustymem add`) also counts. It is a reminder heuristic.
- On macOS, after installing a new build, run `scripts/rekey-keychain-macos.sh` with a copy of the
  old binary (decision 0009), or every secret asks for the login password.

## Published

Public (checked 2026-12-18): https://github.com/joelnicolastorello/rustymem-db; tag `v0.4.0` (2026-12-18) is the latest; each `v*` tag runs
the release workflow for Linux and Windows. macOS is out of GitHub's workflows (its runners were
almost never available): after the workflow creates the release, run
`sh scripts/release-macos.sh` from the tagged commit with a clean tree; it builds both macOS
archives and uploads them. Then `cargo clean`.

## External review of 2026-12-18 (released in 0.4.0)

Done: Security model and Measured token use in the README (auto memory loads only `MEMORY.md`, first
200 lines or 25 KB, so the README no longer says memory files load whole), `reveal-confirm`,
`cred log`, signed build provenance in `release.yml` (from the next tag), `CONTRIBUTING.md`, issue
templates, marketplace owner. Not done: real Linux and Windows tests (dialogs included), GIF,
comparison table with MCP memory servers, one-step install, Homebrew tap and `cargo binstall`, a
real-keychain test in CI, labels on GitHub, measuring the autosave threshold with real use.
Private vulnerability reporting is off on GitHub, so the issue template's security link fails
until it is turned on.

