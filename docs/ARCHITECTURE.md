# Architecture

| Crate | Role | May depend on |
| --- | --- | --- |
| `rustymem-domain` | Valid-only value types (names, bodies, ports, secrets), autosave policy and what counts as a memory save, backup policy. | nothing |
| `rustymem-application` | Use cases, one write per file, queries, ports as traits. | domain |
| `rustymem-infrastructure` | SQLite (rusqlite, FTS5), keychain (keyring), transcript reader, Markdown files, backup files, child programs (`ProgramRunner`), code signature (`SignatureInspector`, `codesign` on macOS), encrypted migration bundles (`MigrationArchive`: `BundleFiles` with Argon2id and XChaCha20-Poly1305). | domain, application |
| `rustymem-presentation` | Command line (clap), hooks, rendering, messages. | domain, application |
| `rustymem-db` | Binary `rustymem`: builds adapters and runs the command. | all |

## Flow

1. `bootstrap` opens the database, the keychain and the file adapters and hands them to
   `presentation::run` as `&dyn` ports.
2. A command parses its arguments into a use case input; the use case validates them into domain
   types and calls the ports.
3. Writes to the database read and write inside one `UnitOfWork` transaction (`BEGIN IMMEDIATE`),
   so two sessions never lose each other's change. Exceptions: the hook bookkeeping saves only
   if the session row is still the one it read (a late hook reads again), and a change that asks
   the owner first (`cred bind`, `cred pin`, `config set`, an assistant's `cred add`) decides
   outside the transaction, then re-reads inside it and fails with a conflict if the credential
   or settings changed meanwhile. The keychain is not part of the transaction: a secret is
   written last and, when the commit fails, the previous value is put back (or the new one
   deleted); `cred rm` deletes a secret only when the row says one is stored, and puts it back
   if the commit fails. Credentials, settings and restores go through `SealKeeper`, which writes
   the new seal in the same transaction (decision 0026).
4. `cred exec` uses the `ProgramRunner` port: the use case validates the variable name, reveals the
   secret and hands both to the adapter, which starts the program without a shell. `doctor` runs
   the keychain round trip through `SecretVault` and asks `SignatureInspector` about the binary.
   The bootstrap reads `CODEX_SANDBOX` once and passes it as `Environment::codex_sandbox`.
   `rustymem ssh` uses the `SshConnector` port instead: the use case gives it only the stored
   destination (`SshTarget`), the remote command and the secret, and the adapter
   (`infrastructure/src/programs/ssh.rs`) builds the fixed ssh command line (decision 0022). A
   bound credential (`Binding::Bound`) is refused by `cred exec`, and `cred bind NAME off` passes
   the gate as the action `unbind`.
5. `migrate export` reads each stored secret through `SecretVault` (a missing one fails the export),
   takes `DatabaseBackup::snapshot` and checks that the set of stored secrets did not change
   meanwhile, then hands both to the `MigrationArchive` port, which seals them with the
   passphrase. `migrate import` opens the bundle, copies the current database to the safety file
   on `--replace`, stores every secret with a journal of what the keychain held, and calls
   `DatabaseBackup::restore`, which migrates and checks a staged copy (integrity, the same tables
   and views as a new database, foreign keys, FTS) before it replaces anything; a failed restore
   gives the keychain back what it held.
6. Every secret that leaves the keychain (`cred show --reveal`, `cred exec`, `migrate export`)
   and the change that turns approvals off pass `SecretGate`. It reads `reveal-confirm` (on by
   default, decision 0016) and asks the `Approver` port when it is on or the action always asks
   (printing, export, turning approvals off). `SystemApprover` asks on macOS with Touch ID or the
   login password (`approval/owner.rs`, LocalAuthentication) and nothing else; elsewhere with a
   system dialog, else the terminal, else refused. Two minutes without an answer refuse. The gate
   writes the request and its outcome through `SecretUseLog` before anything is handed out
   (decisions 0015 and 0019). `RevealSecret` refuses output that is not a terminal; `ExecWithSecret`
   refuses shells and other programs listed in `domain::exec_policy`, and `ChildPrograms` passes
   the program's output through a masker that hides the secret (decision 0020).
7. `rustymem mcp` (`presentation/src/mcp/`) serves memories over MCP with a port set that has no
   credential, keychain or program port (decision 0021).
8. Errors are an enum per layer; presentation maps each one to a message and an exit code.

## Storage

Schema migrations run by `PRAGMA user_version`. Tables are `STRICT` with `CHECK` constraints;
FTS5 external-content tables are kept in step by triggers. WAL mode, foreign keys on, 5 s busy
timeout. Schema 2 added the read count and last read moment of memories; schema 3 added `secret_uses`, the log of requests for secrets (newest 1000 kept); schema 4 stores an explicit `reveal-confirm off` in a database made by an older version, and a new database skips that migration (decision 0016); schema 8 drops remembered approvals when their credential is deleted or changed or the approval window changes (decision 0026). Schema 10 adds `memory_stems`, a full-text index of word stems filled by triggers through the SQL function `rustymem_stems`, which every connection registers (decision 0030). All pending migrations run in one transaction taken before the version is read again, so a creation cut short starts over and two openings never migrate from the same state; a version newer than the build supports is refused before anything is written. The file is created with mode 0600 on Unix. Backups use `VACUUM INTO` a file in a private
temporary folder next to the target, published with a hard link that fails when the name is
taken, so a copy cut short never takes the final name and two copies never share it. `restore`
writes the image into a private temporary file, checks it (`integrity_check`, a schema version
this build supports), migrates that copy and compares its tables, views and triggers with a new
database's, checks foreign keys and the FTS indexes, drops remembered approvals and the image's
seal, and only then copies it over the database file through the SQLite backup API.

## Hooks

- `hook session-start`: prunes hook sessions older than 30 days, takes the daily backup when a
  folder is set, and prints the index. Pinned memories are never cut; topics fill the rest of the
  budget; the names kept for the topic that matches `cwd` fill what is left, last. If memory
  cannot be read it prints one line saying so, still exiting 0.
- `hook stop`: reads only the new complete lines of the transcript since the stored offset and
  hands each tool call (`ToolCall`: name and shell command) to the domain `Activity`, which counts
  the work calls after the last memory save. It prints nothing. `hook user-prompt-submit` and
  `hook session-start` after a compaction (`source` is `compact`) apply the autosave policy for
  their `Moment` and print a nudge as context. A line longer than the 16 MiB read limit is skipped.
