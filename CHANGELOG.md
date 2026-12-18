# Changelog

## Unreleased

- GitHub no longer builds or tests on macOS: its macOS runners are rarely available. The macOS
  release archives are built on the maintainer's Mac with `scripts/release-macos.sh` and uploaded
  to the same release (0.4.0 was released this way); `verify.sh` runs on a Mac before each commit.

## 0.4.0 (2026-12-18)

- New `rustymem config set reveal-confirm on`: `cred show --reveal`, `cred exec` and
  `migrate export` ask for approval first, with a system dialog (Deny is the default; two minutes
  without an answer refuse) or, when no dialog can be shown, at the terminal. With no way to ask
  they refuse with exit code 6. Turning it off also needs an approval (decision 0015).
- New `rustymem cred log [-n N]`: every request for a secret, with its time, credential, the
  command for `cred exec` and whether it was handed out; never the secret (schema 3, newest 1000
  kept).
- `cred show --reveal` on a credential without a stored secret now fails as not found without
  reading the keychain.
- README: a Security model section and a reproducible token benchmark
  (`scripts/benchmark-tokens.sh`).
- Release archives carry signed build provenance; check one with `gh attestation verify`.
- `CONTRIBUTING.md`, issue templates and the marketplace owner.

## 0.3.0 (2026-12-17)

- macOS: `scripts/install-local-macos.sh` builds, signs with an Apple Development identity and
  installs; builds of the same team read the secrets without prompts, so later updates move
  nothing. `install.sh` installs by a rename, keeps the replaced binary and moves the secrets
  itself with `rekey-keychain-macos.sh`, now inside the macOS archives. The move deletes old
  items with the new binary, because the old one can be refused (decision 0011).
- Hooks end with `|| true`, so a binary older than the plugin can never block a prompt.
- New `rustymem migrate export FILE` and `rustymem migrate import FILE [--replace]`: one file,
  sealed with a passphrase (Argon2id and XChaCha20-Poly1305), carries the whole database and every
  keychain secret to a new machine or a reinstall. The passphrase comes from `--passphrase-stdin`
  or a hidden prompt, never an argument. Import refuses a database that holds data unless
  `--replace` is given, which keeps a copy of the current one first. A wrong passphrase, a damaged
  file or an unsupported bundle exit with code 5 (decision 0014).
- The `doctor` tests no longer need a working keychain.
- New `rustymem cred exec NAME [--env VAR] -- PROGRAM [ARGS...]`: runs a program with the secret
  in an environment variable (default `RUSTYMEM_SECRET`), without a shell, the command line or
  the terminal, and exits with the program's code (decision 0013).
- Inside the Codex sandbox (`CODEX_SANDBOX` set), a missing secret or a keychain error says the
  keychain may be out of reach and the command must run outside the sandbox.
- `doctor` checks the keychain with a real store, read and delete round trip and, on macOS,
  prints the code signature of the binary (team or ad-hoc).
- Index: a `Here (<topic>): ...` line with the names kept for the topic that matches the working
  folder (the hook's `cwd`), after the pinned lines; it has the lowest budget priority.
  `rustymem index --here PATH` shows it for a folder (decision 0012).
- Read counts (schema 2): `show` counts a read for each memory it prints. New
  `rustymem list --unused [--days N]` lists active, unpinned memories nobody read or updated for
  N days (1 to 3650, default 60).
- `doctor` warns when the index uses 90 % or more of its budget and when the newest daily backup
  is more than two days old or missing.
- Autosave: only work counts (edit tools and shell commands that are not read-only). The Stop hook
  no longer blocks; the nudge is context at the next prompt (`hook user-prompt-submit`) and after
  a compaction. Defaults: 15 work calls, 3 nudges per session (decision 0010).

## 0.2.0 (2026-12-16)

- Autosave: only saves reset the reminder count (`add`, `append`, `edit`, `cred add`, `import`);
  reads such as `cred show --reveal` no longer do, and calls after the last save still count.
- Index: pinned memories are never cut; topics fill the rest of the budget. `doctor` shows how
  much of the budget is used.
- Hooks: a session that starts without memory is told so on standard output.
- Writes read the stored memory or credential inside their transaction; keychain writes go last.
- New `backup` command and automatic daily backups (`backup-dir`, `backup-keep`).
- `cred add --secret-stdin` asks for the secret without echo at a terminal.
- Import keeps stored memories unless `--replace` is given; export needs a new or empty folder.
- Clearer errors: more than 16 search words, units in length limits.
- Installers stop on a checksum mismatch or a broken archive and build with cargo only when no
  release exists; workflow actions are pinned by commit.
- The `save` skill passes secrets through `SSHPASS` and `PGPASSWORD`, not command arguments.
- `scripts/rekey-keychain-macos.sh` moves keychain secrets to a new build without prompts.
- Fixed: a transcript line longer than 16 MiB no longer stalls the Stop hook.

## 0.1.0

- First version: SQLite store with FTS5 search, keychain-backed credentials, session index hook,
  autosave reminder hook, `save` skill, Markdown import and export, installers for macOS, Linux
  and Windows.
