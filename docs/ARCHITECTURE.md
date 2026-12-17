# Architecture

| Crate | Role | May depend on |
| --- | --- | --- |
| `rustymem-domain` | Valid-only value types (names, bodies, ports, secrets), autosave policy and what counts as a memory save, backup policy. | nothing |
| `rustymem-application` | Use cases, one write per file, queries, ports as traits. | domain |
| `rustymem-infrastructure` | SQLite (rusqlite, FTS5), keychain (keyring), transcript reader, Markdown files, backup files. | domain, application |
| `rustymem-presentation` | Command line (clap), hooks, rendering, messages. | domain, application |
| `rustymem-db` | Binary `rustymem`: builds adapters and runs the command. | all |

## Flow

1. `bootstrap` opens the database, the keychain and the file adapters and hands them to
   `presentation::run` as `&dyn` ports.
2. A command parses its arguments into a use case input; the use case validates them into domain
   types and calls the ports.
3. Every write reads and writes inside one `UnitOfWork` transaction (`BEGIN IMMEDIATE`), so two
   sessions never lose each other's change. Credential secrets go to the keychain last, so a
   keychain failure rolls the database back.
4. Errors are an enum per layer; presentation maps each one to a message and an exit code.

## Storage

Schema migrations run by `PRAGMA user_version`. Tables are `STRICT` with `CHECK` constraints;
FTS5 external-content tables are kept in step by triggers. WAL mode, foreign keys on, 5 s busy
timeout. The file is created with mode 0600 on Unix. Backups use `VACUUM INTO` a hidden
temporary file, restricted to the user and then renamed, so a copy cut short never takes the
final name.

## Hooks

- `hook session-start`: prunes hook sessions older than 30 days, takes the daily backup when a
  folder is set, and prints the index. Pinned memories are never cut; topics fill the rest of the
  budget. If memory cannot be read it prints one line saying so, still exiting 0.
- `hook stop`: reads only the new complete lines of the transcript since the stored offset and
  hands each tool call, with its shell command, to the domain `Activity`, which counts the calls
  after the last memory save. It asks for a save following the autosave policy and never blocks
  twice in a row (`stop_hook_active`). A line longer than the 16 MiB read limit is skipped.
