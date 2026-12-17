# Glossary

- **Memory**: one fact with a name, topic, kind, one-line description and body.
- **Topic**: a group of memories and credentials, shown in the index with counts.
- **Pinned**: a memory whose description is always in the session index, even past the budget.
- **Archived**: hidden from index, list and search; can be restored.
- **Credential**: connection metadata (host, port, user, note); its secret lives in the keychain.
- **Secret variable**: the environment variable (`RUSTYMEM_SECRET` by default) that `cred exec`
  fills for the program it starts; its name is an `EnvVarName`.
- **Keychain probe**: the secret `doctor` stores under `rustymem-doctor-probe`, reads back and
  deletes to prove the keychain works.
- **Index budget**: maximum characters of the session index; topics fill what the pinned
  memories leave.
- **Memory save**: a `rustymem` command that stores knowledge: `add`, `append`, `edit`,
  `cred add`, or `import` without `--dry-run`.
- **Autosave reminder**: a note given as context at the next prompt, or after a compaction, when
  many work calls (edits and non-read-only commands) passed since the last memory save.
- **Daily backup**: `memory-YYYY-MM-DD.db` (UTC date), written at session start into
  `backup-dir`; the newest `backup-keep` stay.
- **Folder topic**: the topic whose name equals a component, or a word of a component, of the
  working folder (deepest wins); the index lists its names on a `Here (...)` line, last in
  priority.
- **Read**: one `show` of a memory; it adds to `read_count` and sets `last_read_at`. A memory is
  unused when its last read, or its last update if never read, is older than N days.
- **Migration bundle**: the encrypted file of `migrate export`: the database image and every
  keychain secret, sealed with a passphrase (Argon2id key, XChaCha20-Poly1305). Format 1.
- **Passphrase**: 12 to 1024 characters that seal a bundle; never stored, never an argument.
- **Safety copy**: `memory-before-import-<unix seconds>.db` next to the database, written by
  `migrate import --replace` before it replaces anything.
