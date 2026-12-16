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

## Open findings (review 2026-12-16)

- Autosave: any `rustymem cred ...` (even `cred show --reveal`) counts as a memory write, and a write anywhere in a stop delta resets the count to zero (`infrastructure/src/transcript.rs`, `SessionProgress::record`). The rule of what counts as a save belongs in the domain.
- The live session index uses 4322 of its 4500-character budget; `render::fit` cuts topics first and then the last pinned lines in alphabetical order.
- Hooks report failures only on standard error; a broken database starts the session without the index and without notice.
- `append`, `edit`, `rm` and `restore` read the memory outside the transaction; two sessions writing the same memory can lose one write.
- No commits yet and no automatic backup of `memory.db`.
- `scripts/install.sh` falls back to `cargo install --git` (main) on a checksum mismatch; workflow actions are pinned by tag, not by commit.
