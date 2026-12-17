# Changelog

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
