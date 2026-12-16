# Architecture

| Crate | Role | May depend on |
| --- | --- | --- |
| `rustymem-domain` | Valid-only value types (names, bodies, ports, secrets), autosave policy. | nothing |
| `rustymem-application` | Use cases, one write per file, queries, ports as traits. | domain |
| `rustymem-infrastructure` | SQLite (rusqlite, FTS5), keychain (keyring), transcript reader, Markdown files. | domain, application |
| `rustymem-presentation` | Command line (clap), hooks, rendering, messages. | domain, application |
| `rustymem-db` | Binary `rustymem`: builds adapters and runs the command. | all |

## Flow

1. `bootstrap` opens the database, the keychain and the file adapters and hands them to
   `presentation::run` as `&dyn` ports.
2. A command parses its arguments into a use case input; the use case validates them into domain
   types and calls the ports.
3. Writes that touch several tables run inside `UnitOfWork` (`BEGIN IMMEDIATE`).
4. Errors are an enum per layer; presentation maps each one to a message and an exit code.

## Storage

Schema migrations run by `PRAGMA user_version`. Tables are `STRICT` with `CHECK` constraints;
FTS5 external-content tables are kept in step by triggers. WAL mode, foreign keys on, 5 s busy
timeout. The file is created with mode 0600 on Unix.

## Hooks

- `hook session-start`: prunes hook sessions older than 30 days and prints the index.
- `hook stop`: reads only the new complete lines of the transcript since the stored offset, counts
  tool calls and memory writes, and asks for a save following the autosave policy. It never
  blocks twice in a row (`stop_hook_active`).
