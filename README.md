# rustymem-db

Long-term memory for Claude Code that costs as few tokens as possible.

Instead of loose Markdown files loaded into every session, memories live in one SQLite database.
Each session starts with a compact index (pinned rules plus topics with counts, about 3,000
characters by default). Claude fetches details only when a topic comes up, with full-text search
that ignores case and accents. Credentials keep their metadata in the database and their secrets
in the system keychain.

## Install

1. Install the binary (macOS, Linux, Windows):

   ```bash
   curl -fsSL https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.sh | sh
   ```

   On Windows: `irm https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.ps1 | iex`.
   Both download the release for your platform, check its SHA-256 and fall back to
   `cargo install --locked --git https://github.com/joelnicolastorello/rustymem-db rustymem-db`.

2. Install the Claude Code plugin:

   ```bash
   claude plugin marketplace add joelnicolastorello/rustymem-db
   ```

   ```bash
   claude plugin install rustymem-db@rustymem-db
   ```

   From a local clone instead: `claude plugin marketplace add /path/to/rustymem-db`, then the
   same install command. Start a new session: the index is loaded at startup.

## Moving from auto memory

1. Back up `~/.claude/projects/<project>/memory` first.
2. Optional topic map, one line per memory: `<name> <topic> [pin]` (`#` starts a comment).
   Unmapped files go to `--topic` (default `general`); front matter `type` becomes the kind.
3. Check, then import:

   ```bash
   rustymem import ~/.claude/projects/<project>/memory --map topics.txt --dry-run
   ```

   Run it again without `--dry-run`. Importing the same folder again replaces, never duplicates.
4. Move passwords out of memory bodies: add each one with
   `printf '%s' "$SECRET" | rustymem cred add <name> -t <topic> -k ssh --host <host> -u <user> --secret-stdin`,
   then replace the password in the memory text with a reference such as `[keychain: <name>]`
   (`rustymem edit <name> -b -`).
5. Turn auto memory off (`"autoMemoryEnabled": false` in `~/.claude/settings.json`) and remove
   the old `.md` files, so the same facts are not loaded twice.
6. If the index ends with `(+N more lines…)`, raise the budget: `rustymem config set index-budget 4500`.
7. Optional, in your `CLAUDE.md`: "Look up hosts and credentials with `rustymem find` and
   `rustymem cred show <name> --reveal` before asking me."

## Other agents

`rustymem` is a plain command, so any agent with a shell (Codex, Gemini CLI, Aider) can share the
same database. Without hooks, add to that agent's instructions file (for example `AGENTS.md`):
"At the start run `rustymem index`; search with `rustymem find`; save with `rustymem add` or
`append`."

## Uninstall

`claude plugin uninstall rustymem-db@rustymem-db`, then delete the binary and, if you want, the
database folder below. Secrets stay in the keychain under the service `rustymem-db` until you
remove them with `rustymem cred rm <name>` or the system keychain app.

## What the plugin does

| Part | Effect |
| --- | --- |
| `SessionStart` hook | Prints the index: pinned memories, topics, a one-line cheat sheet. Runs again after compaction. |
| `Stop` hook | Reads the session transcript incrementally. After 25 tool calls without a memory write, it asks Claude once to save what matters (at most twice per session). |
| `save` skill | `/rustymem-db:save`: what deserves saving and how to do it with few tokens. |
| `bin/rustymem` | Puts the command on the Bash tool's PATH. |

## Commands

| Command | Purpose |
| --- | --- |
| `index` | The session index. |
| `find <words> [-t topic] [-n count]` | One line per hit, memories and credentials. |
| `show <name>...` | Whole memories. |
| `list [--pinned \| --archived \| -t topic]` | One line per memory. |
| `add <name> -t topic -k kind -d line [-b body \| -b -] [--pin] [--replace]` | New memory; `-b -` reads standard input. |
| `append <name> <text \| ->` | Adds a paragraph without rewriting the body. |
| `edit <name> [-d] [-b] [-t] [-k] [--pin \| --unpin]` | Changes fields. |
| `rm <name> [--purge]`, `restore <name>` | Archive, delete for good, bring back. |
| `topics [show <topic> \| set <topic> <description>]` | Topics. |
| `cred add\|show\|list\|rm` | Credentials; `--secret-stdin` stores, `show --reveal` prints only the secret. |
| `config [get \| set <key> <value>]` | `autosave on\|off`, `autosave-threshold 5..1000`, `autosave-limit 0..20`, `index-budget 500..9000`. |
| `import <dir> [--map file] [--dry-run]`, `export <dir>` | Markdown in and out; exports never contain secrets. |
| `doctor` | Database, schema and keychain status. |

Global options: `--db <path>` (or `RUSTYMEM_DB`) and `--json`. Kinds: `user`, `feedback`,
`project`, `reference`. Exit codes: 0 ok, 1 failure, 2 usage, 3 not found, 4 already exists,
5 invalid input. Hooks always exit 0 so a broken database never blocks a session.

## Why it saves tokens

- The index shows descriptions only, trimmed to a budget, never bodies.
- Search answers with one line per hit; Claude opens only what it needs.
- `append` and `edit` send only the change, never the whole memory again.
- Plain text output by default; JSON only with `--json`.

## Keychain notes

- macOS Keychain, Windows Credential Manager and the Linux Secret Service are supported.
- No password prompt in normal use. On macOS, a rebuilt binary is a new program to the keychain,
  which may ask once to allow access.
- Headless Linux without a Secret Service has no keychain: `cred add --secret-stdin` fails with a
  clear error and saves nothing; credentials without a secret still work. `doctor` tells you
  which case you are in.

## Data location

`memory.db` in the platform data folder (`~/Library/Application Support/rustymem-db`,
`~/.local/share/rustymem-db`, `%APPDATA%\rustymem-db\data`). The folder is created private to
your user.

## Development

`sh scripts/verify.sh` runs every gate: format, clippy pedantic, architecture tests, tests,
cargo-deny, cargo-audit, cargo-machete and docs. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

MIT.
