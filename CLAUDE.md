# rustymem-db

Rust workspace with Clean Architecture; everything in English (code, comments, docs) because it
is published.

- Layers: `crates/domain` → `application` → `infrastructure` / `presentation` → `bootstrap`
  (binary `rustymem`). The architecture tests enforce the direction.
- Gate: `sh scripts/verify.sh` must end with `9 passed, 0 failed, 0 skipped` before a commit.
- Auto-push (2026-12-17): `scripts/git-hooks/post-commit` pushes every commit to `origin`; enable once per clone with
  `git config core.hooksPath scripts/git-hooks` (`RUSTYMEM_NO_PUSH=1` skips it). The repository is public since 2026-12-17.
- After a round of builds: `cargo clean`.
- User texts live only in `crates/presentation/src/messages.rs` and its submodules (`messages/secrets.rs`,
  `messages/index.rs`); new texts go to a submodule, `messages.rs` stays under the 400-line cap.
- Secrets never go to the database, logs or export; only `cred show --reveal` prints one. Every secret
  that leaves the keychain passes `SecretGate` (approval when `reveal-confirm` is on, and a row in
  `secret_uses`, shown by `cred log`); see decision 0015. `reveal-confirm` is on by default from
  0.5.0; a database from an older version keeps an explicit `off` (schema 4, decision 0016).
- The assistant uses secrets, never reads them (decisions 0019, 0020): `--reveal` only to a
  terminal; reveal, `migrate export` and turning approvals off always ask; macOS asks with Touch ID
  or the login password (`approval/owner.rs`, no terminal fallback); `cred exec` refuses the
  programs in `domain/src/exec_policy.rs` and masks the secret in the output
  (`infrastructure/src/programs/mask.rs`). Tests cannot reveal: they check refusals.
- `rustymem ssh` and bound credentials (decision 0022, schema 5): the adapter
  `infrastructure/src/programs/ssh.rs` builds the whole ssh command line (sshpass from system
  folders, `-F none`, minimal environment); `cred exec` refuses a bound credential and `cred add`
  cannot change its destination; `cred bind NAME off` always asks. macOS builds are signed with the
  hardened runtime (`--options runtime`) in the install script and both macOS release paths.
- `rustymem agent` (decision 0023): `infrastructure/src/agent/` (Unix socket, one JSON line per
  message), allow list in `domain/src/agent_policy.rs`, wiring in `bootstrap/src/agent.rs`;
  `RUSTYMEM_AGENT` makes `rustymem` forward, `RUSTYMEM_CALLER=agent` marks the children (ssh
  then takes bound credentials only). Claude Code's macOS sandbox allows the keychain service.
- `rustymem mcp` (`presentation/src/mcp/`) gets only memory ports, never credentials (decision 0021).
- The index, `show` and `find` start with the line that marks stored text as data (decision 0017);
  index texts live in `messages/index.rs`.
- Approval adapters (`infrastructure/src/approval/`): the Linux and Windows dialogs are compiled
  on every system, so clippy on the Mac checks them too; their tests that need the real program
  (PowerShell) run only on Windows CI. macOS uses only `owner.rs` (Touch ID), built only there.
- Review of 0.8.2 (decision 0026, unreleased, schema 8): `cred rm` deletes only stored secrets;
  `doctor` probes in `rustymem-db-doctor`; `cred handover` exits 7 when it leaves secrets
  (its `rustymem-db-handover` copies are gone since 0029); `SealKeeper`
  (`infrastructure/src/integrity.rs`) seals credential, settings and restore writes in their
  transaction; the agent's changes of where a secret goes ask (`manage`). Tests use
  `RUSTYMEM_TEST_VAULT` (a folder keychain, debug builds only).
- Third review (decision 0027, unreleased, schema still 8): `RUSTYMEM_TEST_VAULT` is refused in
  release builds and with `RUSTYMEM_AGENT`; integration tests start `rustymem` through
  `bootstrap/tests/common/mod.rs`, which drops every inherited `RUSTYMEM_*`. `migrate import`
  replaces rows in one transaction (`sqlite/restore.rs`) and keeps local protections; handover
  receivers answer through the hidden `cred receive`; daily backups live in
  `<backup-dir>/db-<id>/`; the agent relays bytes as hex chunks; an unreadable seal key is
  `Unverified`. Strict-by-default is pending.
- Fourth review (decision 0028, unreleased, schema still 8): staging files through
  `infrastructure/src/private_files.rs` (`0700`/`0600` from creation); the final credential
  check and keychain read under the write lock (`SecretGate::locked`); MCP rereads `mcp` before
  each request and inside writes; the agent asks for every pin change.
- Versioned keychain per database (decision 0029, unreleased, schema 9): service
  `rustymem-db.<namespace>` (table `installation`), account `NAME#VERSION`, current version in
  `secret_versions`, pending and retired entries in `secret_journal`; port `CredentialSecrets`
  (`application/src/vault.rs`, `conclude`), adapter `infrastructure/src/versioned_vault.rs`
  (tests simulate cuts there and in `bootstrap/tests/safety.rs`), settled at every start in
  `bootstrap/src/main.rs`. A file opened at another path than the one that claimed it is
  read-only for the keychain (`ForeignCopy`, `cred claim`). `cred handover --in-place` moves the
  0.8 shared secrets; a new `handover.db` with a bare `cred add` is a 0.8 sender
  (`is_old_handover_scratch`). Fourth review Part A: `migrate import` checks a clean copy
  (`sqlite/restore.rs`), `backup-dir`/`backup-keep` stay local, setting names are exact,
  `SecretGate::recheck` after approvals. Not tried on the real macOS keychain yet.
- Stemmed search (decision 0030, unreleased, schema 10): `infrastructure/src/stemmer.rs` (Spanish
  and English endings), SQL function `rustymem_stems` registered on every connection
  (`sqlite/stems.rs`), FTS5 table `memory_stems` kept by triggers; `find` lists typed matches
  first, then stem matches (`sqlite/search.rs`).
- Pending work, untested parts and known limits: `docs/PENDING.md` (keep it current; this file
  does not list them).
- `sh scripts/benchmark-tokens.sh [binary]` gives the token table of the README.
- Plugin files are in `plugin/`; the marketplace entry is `.claude-plugin/marketplace.json`.
- Decisions are in `docs/decisions/`.

## Operating notes

- Never run a development build against the real database: use `--db` or `RUSTYMEM_DB` with a
  throwaway file (on 2026-12-17 a `cargo run -- index` moved the real database to schema 2).
- On macOS every build is signed ad hoc, so each keychain secret trusts only the exact installed
  binary (decision 0024). Install with `scripts/install-local-macos.sh`: it moves the secrets
  with `rekey-keychain-macos.sh` (`cred handover`, one Touch ID) **before** replacing the binary,
  because only the installed build, in its place, may delete its items. Never move a secret
  from a copy of the old binary. From 0.9 the installers keep the receiving build and a phase
  record in `~/.local/state/rustymem-db` (`receiver-rustymem`, `install.pending`), back up the
  database first and resume from the record; then `cred handover --in-place` and `cred seal`.
- From 0.8.0 a reinstall also hands over the seal (decision 0025): the install script runs
  `cred seal` with the new build, a second Touch ID. `rustymem agent` runs at login on this Mac
  (`scripts/agent-service.sh`, launchd `io.github.rustymem.agent`); the installers restart it.

## Published

Public: https://github.com/joelnicolastorello/rustymem-db. Tag `v0.8.0` (2026-12-19) is the
latest published release (its CI failed only on the askpass test under Linux, fixed in 0.8.1);
0.8.1 published the same day (tested in LXC 107: 208 tests), then 0.8.2 (skill split, long-memory
warning).
Each `v*` tag runs `release.yml` (Linux and Windows) and `release-macos.yml` (both macOS archives
on one runner, with provenance; it waits for a runner without holding anything up). If no macOS
runner comes, cancel nothing by hand: run `sh scripts/release-macos.sh` from the tagged commit
with a clean tree; it skips archives already uploaded, cancels the waiting run and uploads the
rest (checksum only). Then `cargo clean`.

GitHub state (2026-12-18): private vulnerability reporting is on. The `ci` workflow, disabled by
hand on 2026-12-17, is enabled again: each push runs `verify.sh` on Ubuntu and the tests and
clippy on Windows. macOS is not in its matrix (its job never got a runner), so on macOS only the
local `verify.sh` runs.

## History

- 2026-12-16 review: fixed in 0.2.0 (decisions 0006 to 0009).
- 2026-12-18 external review: released in 0.4.0 (security model, token benchmark,
  `reveal-confirm`, `cred log`, provenance for Linux and Windows, `CONTRIBUTING.md`, issue
  templates).
- 2026-12-18 second external review, fixed in 0.5.0: approvals on by default with old databases
  kept on `off`, the two-minute limit enforced for kdialog, the Windows message box and the
  terminal, the stored-text note in index/`show`/`find`, the `save` skill on `cred exec`, macOS
  provenance through `release-macos.yml`, `SECURITY.md` and private reporting, `docs/PENDING.md`,
  and the README on what Linux and Windows tests cover (decisions 0016 to 0018).
- 2026-12-18 third review (an e-mail on the 0.4.0 product) and the owner's request that the
  assistant never knows a secret, also in 0.5.0: Touch ID approvals, terminal-only reveal, masked
  `cred exec` with refused programs and `--stdin`, `rustymem mcp`, the comparison table
  (decisions 0019 to 0021). Name check: `rustymem` and `rustymem-db` are free on crates.io and
  Homebrew; `williamw520/rustymem` on GitHub is an unrelated memcached client.
- 2026-12-18, 0.6.0 (tagged `v0.6.0`): `rustymem ssh`, credentials bound to their host and the
  hardened runtime on macOS, found missing while testing (`DYLD_INSERT_LIBRARIES` loaded into the
  team-signed binary). Installed on the Mac (schema 5) and tried against Proxmox; backup of the
  database and the 0.5.0 binary in `~/Documents/backups/rustymem-db/2026-12-18-antes-ssh/`.
  Then `rustymem agent` for a sandboxed assistant (decision 0023), tried with integration tests
  and by hand on the Mac, and inside a real Claude Code sandbox on the Mac (works; the keychain
  service is reachable from that sandbox).
- 2026-12-19, 0.7.0 (tagged `v0.7.0`; built and tested in LXC 107, 189 tests, which found the
  `agent --db` bug, fixed before the tag): ad-hoc signing and `cred handover` (decision 0024, schema
  6), so a binary signed with the developer identity no longer reads the secrets. The owner's 81
  secrets moved from 0.6.0 with no prompt; backup of the database and the 0.6.0 binary in
  `~/Documents/backups/rustymem-db/2026-12-19-antes-traspaso/`. The agent tried in Claude Code's
  Linux sandbox in LXC 107 (needs `allowAllUnixSockets` and `enableWeakerNestedSandbox`).
- 2026-12-19, 0.8.0 (decision 0025, schema 7): `rustymem ssh` through
  rustymem's own askpass channel instead of sshpass, pinned host keys (`cred pin`), the seal
  (HMAC key in the keychain service `rustymem-db-integrity`, chained log, `cred seal`,
  `cred log --verify`), strict mode (`exec off`), `rustymem http` through curl configured on
  stdin, and `approval-window` (0 = Touch ID every time, the default; the owner asked for it to
  be a setting because the two ideas clash). Tried on the Mac with a throwaway database: ssh to
  the Proxmox through askpass, pins (fingerprints matched ssh-keygen; a wrong pin refused),
  http with bearer, header, basic and a body against httpbin (secret masked, no redirects),
  and the seal (one Touch ID; legit changes keep it, a hand edit, an edited log row or a
  deleted key break it). The agent service was added the same day.
  Published as `v0.8.0` and installed on the Mac the same day: the handover moved none of the 81
  secrets (macOS refused the 0.7.0 build the deletion of its items) and the installer replaced
  the binary anyway. Moved by hand with the backed-up 0.7.0 binary (`cred exec --stdin` to a
  temporary name, `security delete-generic-password`, then the new build stores it); all 81 read
  by 0.8.0, seal intact. Backup in `~/Documents/backups/rustymem-db/2026-12-19-antes-0-8-0/`.
- 2026-12-19, 0.8.1 (tagged `v0.8.1`; 208 tests passed in LXC 107, Debian 13): the keychain adapter falls back to `security` to delete, the
  rekey script moves what a handover left and fails otherwise, the askpass test accepts a reset
  on Linux, and the README gained measured token costs and a regrouped security model.
- 2026-12-19, 0.8.2 (tagged `v0.8.2`): the plugin skill split into `save` (~540 tokens) and
  `secrets` (~920, only when a credential is needed), and `doctor` warns about memories over
  6,000 bytes. The owner's 29 long memories were split by subject the same day (backup in
  `~/Documents/backups/rustymem-db/2026-12-19-antes-partir-memorias/`).
