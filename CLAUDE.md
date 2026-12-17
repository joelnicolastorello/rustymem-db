# rustymem-db

Rust workspace with Clean Architecture; everything in English (code, comments, docs) because it
is published.

- Layers: `crates/domain` → `application` → `infrastructure` / `presentation` → `bootstrap`
  (binary `rustymem`). The architecture tests enforce the direction.
- Gate: `sh scripts/verify.sh` must end with `9 passed, 0 failed, 0 skipped` before a commit.
- After a round of builds: `cargo clean`.
- User texts live only in `crates/presentation/src/messages.rs`.
- Secrets never go to the database, logs or export; only `cred show --reveal` prints one.
- Plugin files are in `plugin/`; the marketplace entry is `.claude-plugin/marketplace.json`.
- Decisions are in `docs/decisions/`.

## Review of 2026-12-16 (fixed in 0.2.0)

Every finding of the review is fixed on branch `review-fixes`; see `CHANGELOG.md` 0.2.0 and
decisions 0006 to 0009. What the fixes did not cover:

- `scripts/install.ps1` and the Windows and Linux keychains were not run; there is no machine to
  test them here.
- The autosave rule reads shell commands word by word, so text that only looks like a save (for
  example a heredoc line starting with `rustymem add`) also counts. It is a reminder heuristic.
- On macOS, after installing a new build, run `scripts/rekey-keychain-macos.sh` with a copy of the
  old binary (decision 0009), or every secret asks for the login password.
