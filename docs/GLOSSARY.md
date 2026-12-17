# Glossary

- **Memory**: one fact with a name, topic, kind, one-line description and body.
- **Topic**: a group of memories and credentials, shown in the index with counts.
- **Pinned**: a memory whose description is always in the session index, even past the budget.
- **Archived**: hidden from index, list and search; can be restored.
- **Credential**: connection metadata (host, port, user, note); its secret lives in the keychain.
- **Index budget**: maximum characters of the session index; topics fill what the pinned
  memories leave.
- **Memory save**: a `rustymem` command that stores knowledge: `add`, `append`, `edit`,
  `cred add`, or `import` without `--dry-run`.
- **Autosave reminder**: the Stop hook asking Claude to save after many tool calls since the last
  memory save.
- **Daily backup**: `memory-YYYY-MM-DD.db` (UTC date), written at session start into
  `backup-dir`; the newest `backup-keep` stay.
