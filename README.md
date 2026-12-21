# rustymem-db

Long-term memory for Claude Code that costs as few tokens as possible, with a safe place for the
passwords the assistant uses.

Memories live in one SQLite database, not in Markdown files loaded into every session. A session
starts with a compact index (pinned rules plus topics with counts; 3,000 characters by default,
pinned rules never cut). Claude looks up details only when a topic comes up, with full-text search
that ignores case and accents. Credentials keep host and user in the database and the secret in
the system keychain; the assistant uses a secret without reading it, and can be made to ask you
first (Touch ID on macOS).

> **Status (0.8.2 plus the unreleased review fixes, 2026-12-20).** In daily use on one Mac, the
> maintainer's (388 memories, 82 credentials), where the fixes were installed and tried with the
> real keychain: 82 secrets handed over, `cred exec`, ssh and the Touch ID approval work. Linux
> was tested in a Debian 13 container up to 0.8.1 and by GitHub's automated tests since. Nobody
> has run it on a Linux desktop (Secret Service, zenity, kdialog) or a real Windows machine;
> GitHub builds it there and runs the tests and clippy with stand-ins for the dialogs. Expect
> rough edges there and open an issue if something breaks. Pending work: `docs/PENDING.md`.

## Why

Assistants forget between sessions. A `CLAUDE.md` full of facts loads whole every time; Claude
Code's auto memory loads `MEMORY.md`, cut at 200 lines or 25 KB, so past that memories are out of
sight. rustymem-db keeps memory outside the conversation:

- **Fewer tokens:** a short index of topics, not the memories; a few hundred memories cost about
  what a dozen do.
- **Finds things:** full-text search, one line per hit.
- **Rules that never drop:** pinned memories are always in the index.
- **Passwords out of the text:** secrets live in the keychain and are used unseen.
- **Remembers to save:** a hook nudges the assistant after a stretch of work without saving.
- **Safe to keep:** daily backups, transactions, export to Markdown.

## What it costs in tokens

Measured, not promised: tokens are bytes / 4. Reproduce with `sh scripts/benchmark-tokens.sh`.

| Memories (16 topics, 8 pinned) | Auto memory `MEMORY.md` | Missing from that index | rustymem index | One big `CLAUDE.md` |
| ---: | ---: | ---: | ---: | ---: |
| 50 | ~1,386 | 0 | ~461 | ~9,235 |
| 200 | ~5,637 | 0 | ~465 | ~37,257 |
| 500 | ~5,637 | 300 | ~465 | ~93,551 |

The maintainer's 251 memories (18 pinned) measured on 2026-12-19: rustymem index ~1,120 tokens
(budget raised to 5,500); one line per memory ~12,100, cut at 25 KB with about half out of sight;
everything loaded whole ~198,000, more than a 200,000-token context holds. The index grows only
with what you pin (each pinned rule shows whole): keep pinned memories few and short.

| During a session | ~Tokens | When |
| --- | ---: | --- |
| Descriptions of the `save` and `secrets` skills | ~140 | Every session |
| `find` with 3 / 10 hits | ~200 / ~640 | A topic comes up |
| `show` of one memory (median / longest here) | ~470 / ~9,600 | Each memory opened |
| `cred show` (never the secret) | ~65 | Each lookup |
| Autosave reminder | ~95 | At most 3 per session |
| `save` / `secrets` skill instructions | ~540 / ~920 | When Claude loads them |
| MCP tool list (`rustymem mcp`) | ~223 | Per session, MCP clients only |

Free: approvals (the system asks you; the assistant waits up to two minutes), `rustymem agent`
(runs outside the conversation, ~6 MB idle), the `Stop` hook and the seal. Costly: long memories
(read whole; `doctor` names those over 6,000 bytes) and the autosave reminder (`autosave off` or a
lower `autosave-limit` if you prefer).

## Install

1. Binary (macOS, Linux, Windows): `curl -fsSL https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.sh | sh`;
   Windows: `irm https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.ps1 | iex`.
   Both download the release and check its SHA-256 (a broken download stops the install; a
   tampered release is not caught). Without a release for your platform they run
   `cargo install --locked --git https://github.com/joelnicolastorello/rustymem-db rustymem-db`.
   Release archives carry build provenance (Sigstore): Linux and Windows from 0.4.0, macOS from
   0.5.0, except the two macOS archives the maintainer builds by hand when GitHub has no runner
   (`scripts/release-macos.sh`; checksum only). Verify with
   `gh attestation verify rustymem-<target>.tar.gz --repo joelnicolastorello/rustymem-db`.
2. Plugin: `claude plugin marketplace add joelnicolastorello/rustymem-db`, then
   `claude plugin install rustymem-db@rustymem-db` (a local clone works as the marketplace path).
   Start a new session: the index loads at startup.
3. Recommended: `rustymem cred seal` (one approval) and, for a sandboxed assistant,
   `sh scripts/agent-service.sh install`.

From source on macOS: `sh scripts/install-local-macos.sh` builds, signs ad hoc with the hardened
runtime, hands the secrets over (see Keychain notes) and installs.

## What the plugin does

| Part | Effect |
| --- | --- |
| `SessionStart` hook | Prints the index (a line marking stored text as data, pinned memories, topics); runs again after compaction; takes the daily backup; says so if the database is unreadable. |
| `Stop` hook | Counts work (edits, non-read-only shell commands) from the transcript; never blocks or prints. |
| `UserPromptSubmit` hook | After 15 work calls without a save, asks Claude to save (at most 3 per session). Saves are `add`, `append`, `edit`, `cred add`, `import`. |
| `save`, `secrets` skills | What to save cheaply; how to use a credential without reading it. |
| `bin/rustymem` | Puts the command on the Bash tool's PATH. |

## Security model

**The assistant can use a secret, never read it, and nobody but you can see one.** Secrets live
only in the keychain: never in the database, logs, exports, backups or MCP.

### Ways to use a secret, most guarded first

- **`rustymem ssh NAME -- COMMAND`**: one command on the credential's own host. rustymem builds
  the whole ssh line (stored host, port, user; no config file, keys, agents or forwardings) and
  answers ssh's password prompt itself over a private socket, so the password is in no variable,
  argument or file. Output hides it. macOS and Linux, OpenSSH 8.4+.
- **`rustymem http NAME PATH`**: one HTTPS request to the stored host with the secret as bearer,
  basic or a named header (`--auth`). The stored host must be a name or an IP address, never a
  URL. System curl, no curlrc, URL ranges, proxies or redirects, two minutes at most; exit 22 on
  an HTTP error.
- **`cred exec NAME --env VAR -- PROGRAM`**: gives the secret to one program, never a shell, and
  masks it as `********` in the output. Refuses shells, interpreters, wrappers and environment
  printers (also behind `sshpass`); `--stdin` for `sudo -S`. The widest door: the program decides
  what to do with the secret, and your other processes can read its environment.

### Limits on where a secret goes

- **Bound** (`cred add --bound`, `cred bind NAME on`): `cred exec` refuses it, only `ssh` and
  `http` use it, and its host, port, user and kind cannot change. Binding asks nobody; `off`
  always asks you.
- **Pinned host keys** (`cred pin NAME`): prints fingerprints to compare; `ssh` then accepts no
  other key. Changing pins asks you, with the fingerprints before and after; through the agent
  even the first pin asks.
- **Strict mode** (`config set exec off`): secrets reach only `ssh` and `http`. Turning it back on
  asks you.

### Who approves

- **Every use can ask first** (`reveal-confirm`, on by default from 0.5.0; older installations
  keep their `off`). The question shows the command (up to 200 characters, cuts marked), what an
  assistant's change to a credential does, and for how many minutes the answer will also cover
  the same use.
- **macOS: Touch ID** or login password, drawn by the system, so no program can answer it; refused
  without a window session. Linux and Windows: a system dialog, else the terminal (weaker).
- **`approval-window N`** (0 to 480 minutes, default 0): one approval covers the same credential
  and action for N minutes (logged `remembered`). Printing a secret, bundles, handovers and
  changes that weaken a rule always ask; lengthening the window asks.
- **`cred show --reveal`** prints only to a terminal.

### Noticing tampering

- **`cred log`** lists requests (given, approved, remembered, denied, refused for lack of a way to
  ask); `cred log --verify` checks the chain.
- **The seal** (`rustymem cred seal`, asks you): a key in the keychain seals the approval
  settings, credential destinations, bindings, pins, remembered approvals and the log (chained).
  A hand edit of the database shows in `doctor`; until you seal again every use asks and
  `cred exec` is off. An unreadable seal key counts as broken. A reinstall hands the seal over.

### What this does not stop

It stops a tricked or careless assistant and a person at your computer; it is not a sandbox. A
program running as you can still make an allowed program leak a secret in a changed form (the mask
catches it only as it is, never one to three bytes), edit the database (the seal shows it, but
deleting the seal key with every sealed row looks never sealed; `doctor` says so), read the Linux
Secret Service while unlocked, or delete keychain items (macOS asks before reading, not before
deleting). The macOS build uses the hardened runtime and each secret answers only to the exact
build that holds it (decision 0024). For an assistant that sets out to do this, use a sandbox.
Store only what you would let an assistant use: development and lab credentials, test keys.

### Memories are data

The index, `show` and `find` print stored text, which may carry hidden instructions from a copied
page. rustymem marks stored text as data and the `save` skill says to write facts in the
assistant's own words; this is a hint, not a guarantee. Review pinned memories
(`rustymem list --pinned`). Daily backups and `export` never contain secrets; `migrate export`
does, sealed with your passphrase. Vulnerabilities: [SECURITY.md](SECURITY.md), privately.

## Assistant in a sandbox (`rustymem agent`)

Run the assistant sandboxed without access to the database; `rustymem agent`, running as you,
answers it over a Unix socket (macOS and Linux). Through it the assistant gets memory commands,
credential metadata, `cred bind`, `cred pin`, and `ssh`/`http` with **bound** credentials only.
Changing where a secret goes, giving it a new secret or binding it asks you. `cred exec`,
`cred rm`, `migrate`, `export`, `import`, `backup`, `config set` and `--db` are refused. Output
reaches the sandbox byte for byte, in size-limited chunks; the agent takes at most 16
connections and waits 30 seconds for a request.

1. `sh scripts/agent-service.sh install` (launchd on macOS, `systemd --user` on Linux; also
   `remove`, `restart`, `status`), or run `rustymem agent`.
2. `rustymem cred bind NAME on` for each credential the assistant may use.
3. In `~/.claude/settings.json` (macOS paths; Linux: `~/.local/share/rustymem-db`):

```json
{
  "env": { "RUSTYMEM_AGENT": "/Users/YOU/Library/Application Support/rustymem-db/agent.sock" },
  "sandbox": {
    "enabled": true,
    "allowUnsandboxedCommands": false,
    "filesystem": {
      "denyRead": [
        "~/Library/Application Support/rustymem-db/memory.db",
        "~/Library/Application Support/rustymem-db/memory.db-wal",
        "~/Library/Application Support/rustymem-db/memory.db-shm",
        "/folder/of/your/daily/backups"
      ]
    },
    "network": {
      "allowUnixSockets": ["~/Library/Application Support/rustymem-db/agent.sock"]
    }
  },
  "permissions": {
    "deny": [
      "Read(~/Library/Application Support/rustymem-db/**)",
      "Edit(~/Library/Application Support/rustymem-db/**)"
    ]
  }
}
```

The `permissions` rules matter: Claude's Read and Edit tools, hooks and MCP servers run outside
the sandbox. Absolute paths in permission rules start with `//`; `~/` works too. On Linux,
Claude Code's sandbox ignores `allowUnixSockets`: use `"network": {"allowAllUnixSockets": true}`,
and in a container `"enableWeakerNestedSandbox": true`. `allowAllUnixSockets` also opens the
session bus, through which a sandboxed program could ask the Secret Service for secrets: add
`/run/user/UID/bus` to `denyRead` (not tried yet). Tried in real Claude Code sandboxes on macOS
(2.1.337) and Debian 13 in LXC (2.1.347): memory search and `ssh` with a bound credential worked;
an open credential, `cred exec`, the database file and the backup folder were refused.

Never run `rustymem` with `RUSTYMEM_AGENT` set when testing: it forwards to the agent's database.

## Other clients (MCP)

Cursor, Claude Desktop, Codex and others can run `rustymem mcp` (same binary and database):
tools `find`, `show`, `add`, `append` and the resource `rustymem://index`. Memories only, by
construction: no credentials, and the index lists only topics with memories. Register the command
`rustymem` with the argument `mcp`; for Codex, in `~/.codex/config.toml`:

```toml
[mcp_servers.rustymem]
command = "rustymem"
args = ["mcp"]
```

`rustymem config set mcp off` makes it refuse to serve, also in sessions already open (checked
before each request and inside each write).

## How it compares

| | rustymem-db | `CLAUDE.md` in Git | Claude Code auto memory | Typical MCP memory |
| --- | --- | --- | --- | --- |
| A session loads | Compact index, ~465 tokens in the benchmark | The whole file | `MEMORY.md`, 200 lines or 25 KB | Tool list; memories on request |
| Finding a fact | Full-text search, one line per hit | Read the file | Read the topic file | Search, often semantic |
| Scope | Every project and agent on the machine | One repository | One project | One server |
| Team review | No | Yes | No | Depends |
| Secrets | Keychain, used unseen, bound, pinned, approved, sealed | Never there | Never there | Usually not handled |
| Needs | One binary | Git | Nothing | Often a runtime or embeddings |

Use both: shared rules in the repository; personal facts, machine setups and lessons in memory.

## Commands

| Command | Purpose |
| --- | --- |
| `index [--here PATH]` | The session index. |
| `find <words> [-t topic] [-n count]` | One line per hit (memories and credentials); ties break by name. Memories also match other forms of a word (Spanish and English stems) after the words as typed. |
| `show <name>...` | Whole memories; each counts as one read, even if named twice. |
| `list [--pinned \| --archived \| -t topic \| --unused [--days N]]` | One line per memory, one filter at a time. |
| `add <name> -t topic -k kind -d line [-b body \| -b -] [--pin] [--replace]` | New memory. |
| `append <name> <text \| ->`, `edit <name> [-d] [-b] [-t] [-k] [--pin \| --unpin]` | Add a paragraph; change fields. |
| `rm <name> [--purge]`, `restore <name>`, `topics [show \| set]` | Archive, delete, restore; topics. |
| `cred add\|show\|list\|rm` | Credentials; `--secret-stdin` stores, `show --reveal` prints only the secret, only to a terminal, after approval; `rm` deletes only stored secrets. |
| `cred exec <name> [--env VAR \| --stdin] -- <program>` | See Security model; exits with the program's code. |
| `cred bind\|pin\|seal`, `cred log [-n N] [--verify]` | Bind, pin host keys, seal; the request log. |
| `ssh <name> -- <command>`, `http <name> <path> [--method M] [--header 'N: v'] [--auth bearer\|basic\|header=NAME] [--data-stdin]` | See Security model. |
| `mcp` | MCP server, memories only. |
| `config [get \| set <key> <value>]` | `autosave`, `autosave-threshold 5..1000`, `autosave-limit 0..20`, `index-budget 500..9000`, `backup-dir off\|<absolute folder>`, `backup-keep 1..365`, `reveal-confirm`, `mcp`, `exec` (`off` = strict), `approval-window 0..480`. |
| `import <dir> [--map file] [--dry-run] [--replace]`, `export <dir>` | Markdown in and out; exports never hold secrets and are readable only by you. Files that share a name are all skipped; a file over 1 MiB or not UTF-8 stops the import. |
| `backup <file>` | A consistent copy of the database. |
| `migrate export <file>`, `migrate import <file> [--replace]` | The whole installation with secrets, sealed by passphrase. |
| `doctor` | Database and schema, a real keychain round trip (own service, never a credential's), macOS signature, seal and log chain, index size, backups, long memories. Opening a database newer than the build never changes it. |

Global options: `--db <path>` (or `RUSTYMEM_DB`), `--json`. Kinds: `user`, `feedback`, `project`,
`reference`. Exit codes: 0 ok, 1 failure (also a change that raced another one: run it again),
2 usage, 3 not found, 4 already exists, 5 invalid input or bundle, 6 secret not handed out,
7 `cred handover` left secrets where they were (it names them as `pending NAME`). Hooks
always exit 0.

## Moving from auto memory

1. Back up `~/.claude/projects/<project>/memory`.
2. Optional topic map, one line per memory: `<name> <topic> [pin]`.
3. `rustymem import <folder> --map topics.txt --dry-run`, then again without `--dry-run`
   (re-importing keeps stored memories; `--replace` overwrites).
4. Move passwords out of memory text:
   `printf '%s' "$SECRET" | rustymem cred add <name> -t <topic> -k ssh --host <host> -u <user> --secret-stdin`
   (at a terminal, omit the pipe: it asks without echo), then replace the text with
   `[keychain: <name>]`.
5. Set `"autoMemoryEnabled": false` in `~/.claude/settings.json` and remove the old `.md` files.
6. If the index ends with `(+N more lines…)`, `rustymem config set index-budget 4500`.

## Keychain notes

- macOS Keychain, Windows Credential Manager and the Linux Secret Service. Headless Linux without
  a Secret Service has no keychain: `cred add --secret-stdin` fails clearly and saves nothing.
- Each database keeps its secrets in its own keychain service, `rustymem-db.<namespace>`, one
  entry per version; the current version is committed with the change and a cut is finished at
  the next start (decision 0029). Secrets of 0.8 stay in the shared service `rustymem-db` until
  `rustymem cred handover --in-place` moves them (the installers run it; exit 7 lists what is
  left, run it again to go on). A copy of the database file reads secrets but changes none until
  `cred claim`.
- macOS builds are signed ad hoc, so each secret trusts only its exact build and a new version
  must take them over. The installers do it before replacing the binary: the installed build runs
  `cred handover` (one Touch ID), then `cred seal` with the new one (a second). The new build
  writes a version the old one reserved and confirms it (`received NAME BYTES`); a stopped move
  replaces nothing and running the installer again resumes it with the same kept build.
  `cred handover --to OLD --shared` gives the secrets back to a 0.8 build.
- If macOS refuses the old build the deletion of an item, rustymem deletes it with the system's
  `security` tool (seen once, 2026-12-19).
- Tests and the benchmark use a folder-based keychain (`RUSTYMEM_TEST_VAULT`) that only debug
  builds accept and never next to `RUSTYMEM_AGENT`; they drop every inherited `RUSTYMEM_*`.
- The Codex sandbox cannot reach the keychain (`CODEX_SANDBOX` is detected).

## Backups

- `rustymem backup <file>`: a consistent copy (`VACUUM INTO`), readable only by you.
- `config set backup-dir <absolute folder>`: one copy a day at session start, in
  `<folder>/db-<id>/memory-YYYY-MM-DD.db` (UTC; `<id>` from the database's path, so databases
  sharing a folder never prune each other). The newest `backup-keep` stay (30); other files,
  including copies from older versions directly in the folder, are never touched. A failed backup
  shows in the index; `doctor` shows count and latest. Copies dated after today (a wrong clock)
  are neither counted nor pruned, and an empty file is not a backup.
- To restore: quit sessions that use memory and copy a backup over `memory.db`.

## Moving to a new machine or reinstalling

- `migrate export <file>` writes the database and every secret, encrypted with a 12 to 1024
  character passphrase (Argon2id, XChaCha20-Poly1305), typed twice without echo or via
  `--passphrase-stdin`. Lose the passphrase and the file is useless. A missing secret or a change
  to the database during the export stops it.
- `migrate import <file>` needs an empty installation, with no secret log or seal either (or
  `--replace`, after saving a copy as
  `memory-before-import-<unix seconds>.db`). The bundle is migrated and checked on a copy first
  (schema, columns, foreign keys, rows, both search indexes, exact secrets) and read through this
  build's own views in a clean database; then the rows and keychain versions change in one
  transaction, and a failure deletes only the new versions. It never weakens
  local protections (`reveal-confirm`, `exec`, `mcp`, a shorter `approval-window`, `backup-dir`
  and `backup-keep` keep their local value; the result lists them). A wrong passphrase or damaged file gives one message
  (exit 5) and changes nothing.
- Keep the bundle as private as the keychain and delete it when done.

## Uninstall

`claude plugin uninstall rustymem-db@rustymem-db`, delete the binary and, if you want, the
database folder (`~/Library/Application Support/rustymem-db`, `~/.local/share/rustymem-db`,
`%APPDATA%\rustymem-db\data`). Secrets stay in the keychain services `rustymem-db.<namespace>`
(see `doctor`) and `rustymem-db` until `rustymem cred rm <name>` or the system keychain app
removes them.

## Development

`sh scripts/verify.sh` runs every gate: format, clippy pedantic, architecture tests, tests,
cargo-deny, cargo-audit, cargo-machete and docs. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
and [docs/PENDING.md](docs/PENDING.md).

## License

MIT.
