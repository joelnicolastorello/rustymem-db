# rustymem-db

Long-term memory for Claude Code and Codex that costs as few tokens as possible.

Instead of loose Markdown files loaded into every session, memories live in one SQLite database.
Each session starts with a compact index (pinned rules plus topics with counts, about 3,000
characters by default; pinned rules are never cut). Claude fetches details only when a topic comes up, with full-text search
that ignores case and accents. Credentials keep their metadata in the database and their secrets
in the system keychain.

## Why

AI coding assistants forget everything between sessions. The usual fix, Markdown memory files,
gets loaded whole into every session: the more the assistant remembers, the more tokens each
session burns before you type anything, until the files are trimmed and facts get lost.

rustymem-db keeps the memory outside the conversation and loads only what is needed:

- **Fewer tokens.** A session starts with a short index of descriptions, not the memories
  themselves; a few hundred memories cost about the same as a dozen.
- **Finds things.** Full-text search that ignores case and accents, one line per hit; the
  assistant opens only what it needs.
- **Rules that never drop.** Pinned memories, such as how you want to work, are always in the
  index.
- **Passwords out of the text.** Hosts and users live in the database; secrets live in the system
  keychain and are never printed unless asked for.
- **Remembers to save.** After many steps without saving, a hook reminds the assistant once.
- **One memory for several assistants.** Claude Code and Codex (or any agent with a shell) read
  and write the same database.
- **Safe to keep.** Daily backups, transactions, and an export to plain Markdown.

## Install

1. Install the binary (macOS, Linux, Windows):

   ```bash
   curl -fsSL https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.sh | sh
   ```

   On Windows: `irm https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.ps1 | iex`.
   Both download the release for your platform and check its SHA-256. Only when no release
   exists for your platform do they build it with
   `cargo install --locked --git https://github.com/joelnicolastorello/rustymem-db rustymem-db`;
   a checksum mismatch or a broken archive stops the install.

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

   Run it again without `--dry-run`. Importing the same folder again keeps the memories already
   stored and never duplicates; add `--replace` to overwrite them.
4. Move passwords out of memory bodies: add each one with
   `printf '%s' "$SECRET" | rustymem cred add <name> -t <topic> -k ssh --host <host> -u <user> --secret-stdin`,
   then replace the password in the memory text with a reference such as `[keychain: <name>]`
   (`rustymem edit <name> -b -`). At a terminal, leave out the `printf` pipe: `--secret-stdin`
   then asks for the secret without showing it.
5. Turn auto memory off (`"autoMemoryEnabled": false` in `~/.claude/settings.json`) and remove
   the old `.md` files, so the same facts are not loaded twice.
6. If the index ends with `(+N more lines…)`, raise the budget: `rustymem config set index-budget 4500`.
   Pinned memories always show; if they alone take more than the budget, the index says so.
7. Optional, in your `CLAUDE.md`: "Look up hosts and credentials with `rustymem find` and
   `rustymem cred show <name> --reveal` before asking me."

## Using it with Codex

Codex has no plugin for this, but `rustymem` is a plain command, so Codex shares the same database
as Claude Code. Tested with Codex CLI 0.177 on macOS.

1. Install the binary (step 1 of Install).
2. Codex runs commands in a sandbox that cannot open the database, so every `rustymem` command
   fails with "Operation not permitted". Make the data folder writable in `~/.codex/config.toml`
   (on Linux the folder is `~/.local/share/rustymem-db`):

```toml
[sandbox_workspace_write]
writable_roots = ["/Users/<you>/Library/Application Support/rustymem-db"]
```

3. Tell Codex to use it, in `~/.codex/AGENTS.md` or a project's `AGENTS.md`: "Your memory is
   rustymem. At the start run `rustymem index`; search with `rustymem find <words>` and read with
   `rustymem show <name>`; save with `rustymem add` or `rustymem append`."

Memories then work. The sandbox still hides the keychain, so `cred show --reveal` answers "secret
not found"; secrets are readable only when Codex runs with full access. Codex has no hooks here,
so there is no automatic index at start or save reminder: the `AGENTS.md` text does that job.

The same `AGENTS.md` approach works for other agents with a shell, such as Gemini CLI or Aider.

## Uninstall

`claude plugin uninstall rustymem-db@rustymem-db`, then delete the binary and, if you want, the
database folder below. Secrets stay in the keychain under the service `rustymem-db` until you
remove them with `rustymem cred rm <name>` or the system keychain app.

## What the plugin does

| Part | Effect |
| --- | --- |
| `SessionStart` hook | Prints the index: pinned memories, topics, a one-line cheat sheet. Runs again after compaction. Takes the daily backup when a backup folder is set. If the database cannot be read, it prints one line saying memory is unavailable, so Claude can tell you. |
| `Stop` hook | Reads the session transcript incrementally. After 25 tool calls since the last memory save, it asks Claude once to save what matters (at most twice per session). Saves are `add`, `append`, `edit`, `cred add` and `import`; reads such as `cred show --reveal` do not count. |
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
| `cred add\|show\|list\|rm` | Credentials; `--secret-stdin` stores (piped, or typed without echo at a terminal), `show --reveal` prints only the secret. |
| `config [get \| set <key> <value>]` | `autosave on\|off`, `autosave-threshold 5..1000`, `autosave-limit 0..20`, `index-budget 500..9000`, `backup-dir off\|<absolute folder>`, `backup-keep 1..365`. |
| `import <dir> [--map file] [--dry-run] [--replace]`, `export <dir>` | Markdown in and out; exports never contain secrets and go into a new or empty folder. |
| `backup <file>` | A consistent copy of the database in a new file. |
| `doctor` | Database, schema, keychain, index size and backups. |

Global options: `--db <path>` (or `RUSTYMEM_DB`) and `--json`. Kinds: `user`, `feedback`,
`project`, `reference`. Exit codes: 0 ok, 1 failure, 2 usage, 3 not found, 4 already exists,
5 invalid input. Hooks always exit 0 so a broken database never blocks a session; the session
start hook says so in its output instead.

## Why it saves tokens

- The index shows descriptions only, trimmed to a budget, never bodies.
- Search answers with one line per hit; Claude opens only what it needs.
- `append` and `edit` send only the change, never the whole memory again.
- Plain text output by default; JSON only with `--json`.

## Keychain notes

- macOS Keychain, Windows Credential Manager and the Linux Secret Service are supported.
- No password prompt in normal use. On macOS each secret trusts only the exact binary that stored
  it, so a new version (built or downloaded) would ask for the keychain password once per secret.
  Before updating, keep a copy of the old binary; after updating, run
  `sh scripts/rekey-keychain-macos.sh <old copy> <new binary>`. It moves every secret to the new
  binary, checks each one, and can be run again if it stops.
- Headless Linux without a Secret Service has no keychain: `cred add --secret-stdin` fails with a
  clear error and saves nothing; credentials without a secret still work. `doctor` tells you
  which case you are in.

## Backups

- `rustymem backup <file>` writes a consistent copy of the database (`VACUUM INTO`) to a new
  file, readable only by you.
- `rustymem config set backup-dir <absolute folder>` turns on one automatic copy per day, taken at
  session start: `memory-YYYY-MM-DD.db`, dated in UTC. The newest `backup-keep` copies stay
  (30 by default); other files in the folder are never touched. `doctor` shows how many there are
  and the latest, and a failed backup is reported in the session index.
- To restore, quit the sessions that use memory and copy a backup over `memory.db`.

## Data location

`memory.db` in the platform data folder (`~/Library/Application Support/rustymem-db`,
`~/.local/share/rustymem-db`, `%APPDATA%\rustymem-db\data`). The folder is created private to
your user.

## Development

`sh scripts/verify.sh` runs every gate: format, clippy pedantic, architecture tests, tests,
cargo-deny, cargo-audit, cargo-machete and docs. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

MIT.
