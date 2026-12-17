# rustymem-db

Rust workspace with Clean Architecture; everything in English (code, comments, docs) because it
is published.

- Layers: `crates/domain` → `application` → `infrastructure` / `presentation` → `bootstrap`
  (binary `rustymem`). The architecture tests enforce the direction.
- Gate: `sh scripts/verify.sh` must end with `9 passed, 0 failed, 0 skipped` before a commit.
- Auto-push (2026-12-17): `scripts/git-hooks/post-commit` pushes every commit to `origin`; enable once per clone with
  `git config core.hooksPath scripts/git-hooks` (`RUSTYMEM_NO_PUSH=1` skips it). The repository is public since 2026-12-17.
- After a round of builds: `cargo clean`.
- User texts live only in `crates/presentation/src/messages.rs`.
- Secrets never go to the database, logs or export; only `cred show --reveal` prints one.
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

Private again since 2026-12-17 until the pending work below is polished (it was public on
2026-12-16): https://github.com/joelnicolastorello/rustymem-db; tag `v0.3.0` (2026-12-17, all five assets built by GitHub) runs
the release workflow. GitHub cancelled the x86_64-apple-darwin job twice for lack of macOS
runners, so that 0.2.0 asset was built on the maintainer's Mac and uploaded by hand.

## Pending (to polish before announcing it more widely)

- Windows and Linux keychains and `install.ps1` are still untested (no machine here).
- Codex sandbox: the keychain stays out of reach there (the message now says so); a broker
  outside the sandbox would be needed for secrets.
- Never run a development build against the real database: use `--db` or `RUSTYMEM_DB` with a
  throwaway file (on 2026-12-17 a `cargo run -- index` moved the real database to schema 2).
