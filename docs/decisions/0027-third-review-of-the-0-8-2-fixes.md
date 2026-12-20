# 0027 A third review of the 0.8.2 fixes: isolation, restore, approvals and the agent

A third, independent review (2026-12-20) read the uncommitted fixes of decision 0026 and listed
25 findings. This records what changed, and the three left as decisions for later.

## Tests and the benchmark never reach a real installation

`RUSTYMEM_TEST_VAULT` is refused by a release build, and refused together with
`RUSTYMEM_AGENT`, before anything is opened: a test that inherited an agent socket would
otherwise have its command run by the real agent against the real database. Every integration
test starts `rustymem` through one helper that removes every inherited `RUSTYMEM_*` variable,
and `scripts/benchmark-tokens.sh` unsets them.

## Restore replaces rows, not the file

`migrate import` checks the image on a private copy (schema objects, the columns of every
copied table, foreign keys, every row through the repositories, and both search indexes with
FTS5's `integrity-check`) and checks that its stored secrets are exactly the bundle's, with no
name twice. The rows are then replaced inside the caller's transaction, under the seal, together
with the keychain writes; a failure gives the keychain back what it held. With `--replace` the
safety copy is taken first and a commit by anyone after it (`PRAGMA data_version`) is a
conflict. The restored settings never weaken this installation: `reveal-confirm` and `exec`
stay on if on here, `approval-window` takes the shorter value and `backup-dir` stays local; the
result names them. `migrate export` reads the secrets under the write lock and fails when the
database changes between that read and its snapshot.

## Approvals are decided on the state they were asked about

- An assistant's change to a credential that was missing when it asked conflicts when one
  appears before the write.
- A remembered approval is written in one transaction that checks the credential is still the
  one approved and takes the shorter of the window asked under and the window now.
- The question says what it covers: the command with argument boundaries kept and a cut marked
  (also in the macOS prompt), the concrete change of a `manage` request, and how many minutes a
  remembered approval will cover.
- A database that was sealed but whose seal key cannot be read now is `Unverified`: handled as a
  broken seal (every use asks, no `cred exec`) and its credential and settings writes are
  refused with the reason, instead of being treated as never sealed.

## The handover confirms what was received

`cred handover` gives each secret to the new build's hidden `cred receive NAME`, which stores it
as it is (a final line break included), reads it back, and prints `received NAME BYTES`; only
that exact line counts as received. The bundle keeps a trailing line break too. When the
handover exits 7 it lists `pending NAME`, and the rekey script moves exactly those.

## The agent relays bytes

Output travels as hexadecimal chunks of 32 KiB, so a binary download arrives unchanged; every
message has a size limit on both sides (34 MiB for a request, which fits 16 MiB of input, 1 MiB
for an output message). A relay or input failure turns the exit code into 1. The server serves at
most 16 connections at once and gives each 30 seconds to send its request.

## Smaller fixes

- Daily backups go to `<backup-dir>/db-<id>/`, `<id>` from the database's full path; copies in
  the folder itself (from older versions or other databases) are never pruned. Dates are real
  calendar dates.
- A newer schema is refused before the file mode or the journal mode is changed.
- `show` reads and counts in one transaction; a memory that vanished in between is a conflict,
  and a name asked twice counts once.
- `import` skips every file of a name another file of the same import uses, in the dry run and
  the import alike.
- `find` breaks rank ties by name and searches again with any word only when two or more useful
  words remain.
- The autosave reader keeps the newest tool call that has no result yet for the next read, so a
  save whose result lands later still counts; a hook that loses three save races reports it on
  standard error and keeps its output.
- One transaction closing (`atomically`) for the unit of work and the seal, with nested
  savepoints, a rollback after a failed commit or release, and the rollback error reported.
- The MCP index is built in the application from topics with memories, without credential
  counts. `doctor` asks SQLite only for the name and byte length of active memories over the
  limit.
- The file cap counts every line outside `#[cfg(test)]` items, also after a test helper.

## Left for later

- **A keychain namespace per database** (finding 2, decision 0026). Needs a row holding an
  installation id, versioned keychain entries, a rule for when a copy keeps the id, and a
  handover that carries it; it must be tried on the real macOS keychain with the rekey script.
- **Versioned keychain writes** (finding 7). The previous value is kept in memory and put back
  when the commit fails; between the failed commit and that put-back another process can store
  a newer value, which the put-back overwrites, and a crash leaves the keychain ahead. The fix
  is an entry per version, committed as the current reference in SQLite, with a journal of
  pending operations; it shares the namespace work above.
- **Strict mode by default** (finding 15). `cred exec` gives the whole secret to the program
  and masks only literal matches of four bytes or more; the refusal text no longer says it never
  shows the secret. Turning `exec` off for new installations changes how every current user
  works, so it waits for the owner's decision; `rustymem ssh` and `rustymem http` stay the
  first choice in the docs and the skill.
- `doctor` still coordinates its queries in the presentation layer (finding 24); its SQL no
  longer loads bodies, and the MCP index moved to the application.
- FTS5's own `rank` was not compared with the current BM25 weights (finding 22).
