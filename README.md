# rustymem-db

Long-term memory for Claude Code that costs as few tokens as possible.

Instead of loose Markdown files loaded into every session, memories live in one SQLite database.
Each session starts with a compact index (pinned rules plus topics with counts, about 3,000
characters by default; pinned rules are never cut). Claude fetches details only when a topic comes up, with full-text search
that ignores case and accents. Credentials keep their metadata in the database and their secrets
in the system keychain.

> **Status:** tested and in daily use on macOS only. The Windows and Linux builds compile and
> pass the automated tests, but have not been tried on a real machine yet: expect rough edges
> there, and please open an issue if something breaks.

## Why

AI coding assistants forget everything between sessions. The usual fixes grow with what they
remember: a `CLAUDE.md` full of facts is loaded whole into every session, and Claude Code's auto
memory loads an index, `MEMORY.md`, with a line per memory, up to its first 200 lines or 25 KB.
Past that, the rest of the index is dropped and those memories are out of sight.

rustymem-db keeps the memory outside the conversation and loads only what is needed:

- **Fewer tokens.** A session starts with a short index of topics, not the memories themselves;
  a few hundred memories cost about the same as a dozen (see Measured token use).
- **Finds things.** Full-text search that ignores case and accents, one line per hit; the
  assistant opens only what it needs.
- **Rules that never drop.** Pinned memories, such as how you want to work, are always in the
  index.
- **Passwords out of the text.** Hosts and users live in the database; secrets live in the system
  keychain and are never printed unless asked for.
- **Remembers to save.** After a stretch of work without saving, a hook nudges the assistant at the next prompt.
- **Safe to keep.** Daily backups, transactions, and an export to plain Markdown.

## Measured token use

What a session start loads, for synthetic memories of about 900 characters each in 16 topics,
8 of them pinned. Reproduce it with `sh scripts/benchmark-tokens.sh`; tokens are estimated as
bytes divided by 4.

| Memories | Auto memory: `MEMORY.md` loaded, bytes (~tokens) | Memories missing from that index | rustymem index, bytes (~tokens) | All in one `CLAUDE.md`, bytes (~tokens) |
| ---: | ---: | ---: | ---: | ---: |
| 50 | 5,541 (~1,386) | 0 | 1,675 (~419) | 36,937 (~9,235) |
| 200 | 22,548 (~5,637) | 0 | 1,692 (~423) | 149,025 (~37,257) |
| 500 | 22,548 (~5,637) | 300 | 1,692 (~423) | 374,203 (~93,551) |

How to read it:

- The rustymem index stays the same size as memories grow, because it lists topics with counts,
  not one line per memory. The full-text search reaches every memory, so none falls out of
  sight.
- Against auto memory with one index line per memory, the saving is about 1,000 tokens per
  session at 50 memories and about 5,200 from 200 on, where auto memory also stops showing
  memories.
- A hand-curated `MEMORY.md`, with one line per group of memories, can be as small as the
  rustymem index. The maintainer's own, 40 lines for 237 memory files, was about 4,300 bytes, the
  same as the rustymem index for those memories.
- Reading one memory costs about the same both ways: the whole memory. rustymem adds a search
  first, one line per hit.

## Install

1. Install the binary (macOS, Linux, Windows):

   ```bash
   curl -fsSL https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.sh | sh
   ```

   On Windows: `irm https://raw.githubusercontent.com/joelnicolastorello/rustymem-db/main/scripts/install.ps1 | iex`.
   Both download the release for your platform and check its SHA-256. Only when no release
   exists for your platform do they build it with
   `cargo install --locked --git https://github.com/joelnicolastorello/rustymem-db rustymem-db`;
   a checksum mismatch or a broken archive stops the install. The checksum comes from the same
   release as the binary, so it catches a broken download, not a tampered release. From 0.4.0 on,
   the Linux and Windows archives carry a signed build provenance (GitHub artifact attestations,
   Sigstore); to check that one was built by this repository's release workflow, download it and
   run `gh attestation verify rustymem-<target>.tar.gz --repo joelnicolastorello/rustymem-db`.
   The macOS archives are built on the maintainer's Mac (`scripts/release-macos.sh`), because
   GitHub's macOS runners are rarely available, so they have the checksum only.

2. Install the Claude Code plugin:

   ```bash
   claude plugin marketplace add joelnicolastorello/rustymem-db
   ```

   ```bash
   claude plugin install rustymem-db@rustymem-db
   ```

   From a local clone instead: `claude plugin marketplace add /path/to/rustymem-db`, then the
   same install command. Start a new session: the index is loaded at startup.

## Security model

rustymem-db keeps secrets out of memory files, the database, exports and backups. It does not
keep them from the assistant: that is what it is for. Know what that means before you store one.

- **The assistant can read every stored secret.** `cred show --reveal` prints one and
  `cred exec` hands one to a program. A prompt injection, such as a web page, issue, e-mail or
  file with hidden instructions, can make the assistant use a secret for someone else or print
  it where others can read it.
- **Store only what you would let an assistant use**: development and lab credentials, test API
  keys, low-risk accounts. Never banking, payment or recovery credentials, and never the keys to
  production systems you cannot afford to lose.
- **Turn on approvals** to decide each time: `rustymem config set reveal-confirm on`. Then
  `cred show --reveal`, `cred exec` and `migrate export` show a system dialog that names the
  credential and, for `cred exec`, the whole command; Deny is the default and two minutes without
  an answer refuse. Without a dialog (an SSH session, a headless machine) it asks at the
  terminal, and with neither it refuses. Turning approvals off needs an approval too.
- **Check what happened**: `rustymem cred log` lists every request for a secret (time,
  credential, command, given, approved, denied or refused for lack of a way to ask), approvals on
  or off. It never holds the secret itself.
- **What this does not stop.** Approvals guard against an assistant that is tricked, not against
  a program that already runs as you. Such a program can edit the database (turn approvals off,
  delete log rows), point rustymem at a database of its own, read the Linux Secret Service
  directly while it is unlocked, or click the dialog with desktop-control tools. On macOS the
  keychain still asks for your login password when another program reads a rustymem item. To
  keep an assistant from editing the database, deny it shell access to `sqlite3` in your Claude
  Code permissions.
- **`cred exec` is safer than `--reveal`, not private.** The secret never passes through a shell,
  the command line or the terminal, but other processes of your user can read a running
  program's environment.
- Daily backups and `export` never contain secrets. `migrate export` does, sealed with your
  passphrase; keep that file as private as the keychain.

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

## Uninstall

`claude plugin uninstall rustymem-db@rustymem-db`, then delete the binary and, if you want, the
database folder below. Secrets stay in the keychain under the service `rustymem-db` until you
remove them with `rustymem cred rm <name>` or the system keychain app.

## What the plugin does

| Part | Effect |
| --- | --- |
| `SessionStart` hook | Prints the index: pinned memories, the names kept for the folder it started in, topics, a one-line cheat sheet. Runs again after compaction. Takes the daily backup when a backup folder is set. If the database cannot be read, it prints one line saying memory is unavailable, so Claude can tell you. |
| `Stop` hook | Reads the session transcript incrementally and counts work (edit tools and shell commands that are not read-only); it never blocks or prints. |
| `UserPromptSubmit` hook | After 15 work calls since the last memory save, adds a short note as context asking Claude to save what matters (at most 3 per session). `SessionStart` does the same after a compaction. Saves are `add`, `append`, `edit`, `cred add` and `import`; reads such as `cred show --reveal` do not count. |
| `save` skill | `/rustymem-db:save`: what deserves saving and how to do it with few tokens. |
| `bin/rustymem` | Puts the command on the Bash tool's PATH. |

## Commands

| Command | Purpose |
| --- | --- |
| `index [--here PATH]` | The session index; `--here` adds the names kept for the topic that matches a folder. |
| `find <words> [-t topic] [-n count]` | One line per hit, memories and credentials. |
| `show <name>...` | Whole memories; each one counts as a read. |
| `list [--pinned \| --archived \| -t topic \| --unused [--days N]]` | One line per memory; `--unused` lists unpinned memories not read or updated for N days (1..3650, default 60), oldest first. |
| `add <name> -t topic -k kind -d line [-b body \| -b -] [--pin] [--replace]` | New memory; `-b -` reads standard input. |
| `append <name> <text \| ->` | Adds a paragraph without rewriting the body. |
| `edit <name> [-d] [-b] [-t] [-k] [--pin \| --unpin]` | Changes fields. |
| `rm <name> [--purge]`, `restore <name>` | Archive, delete for good, bring back. |
| `topics [show <topic> \| set <topic> <description>]` | Topics. |
| `cred add\|show\|list\|rm` | Credentials; `--secret-stdin` stores (piped, or typed without echo at a terminal), `show --reveal` prints only the secret. |
| `cred log [-n N]` | The newest requests for secrets (1..50, default 20); never a secret. |
| `cred exec <name> [--env VAR] -- <program> [args]` | Runs a program with the secret in `VAR` (default `RUSTYMEM_SECRET`), with no shell and nothing on the command line; exits with the program's code. Other processes of your user can read a running program's environment. |
| `config [get \| set <key> <value>]` | `autosave on\|off`, `autosave-threshold 5..1000`, `autosave-limit 0..20`, `index-budget 500..9000`, `backup-dir off\|<absolute folder>`, `backup-keep 1..365`, `reveal-confirm on\|off` (see Security model). |
| `import <dir> [--map file] [--dry-run] [--replace]`, `export <dir>` | Markdown in and out; exports never contain secrets and go into a new or empty folder. |
| `backup <file>` | A consistent copy of the database in a new file. |
| `migrate export <file>`, `migrate import <file> [--replace]` | The whole installation (database and keychain secrets) in one file sealed with a passphrase; see Moving to a new machine. |
| `doctor` | Database, schema, a real keychain round trip (store, read, delete), on macOS the signature of the binary (team or ad-hoc), index size and backups; warns when the index uses 90 % of its budget or the newest daily backup is over two days old. |

Global options: `--db <path>` (or `RUSTYMEM_DB`) and `--json`. Kinds: `user`, `feedback`,
`project`, `reference`. Exit codes: 0 ok, 1 failure, 2 usage, 3 not found, 4 already exists,
5 invalid input or an unusable migration bundle, 6 a secret not approved. Hooks always exit 0 so a broken database never blocks a session; the session
start hook says so in its output instead.

## Why it saves tokens

- The index shows descriptions only, trimmed to a budget, never bodies.
- Search answers with one line per hit; Claude opens only what it needs.
- `append` and `edit` send only the change, never the whole memory again.
- Plain text output by default; JSON only with `--json`.

## Keychain notes

- macOS Keychain, Windows Credential Manager and the Linux Secret Service are supported.
- No password prompt in normal use. On macOS an ad-hoc signed binary (the release downloads and
  plain `cargo` builds) is known to the keychain only by its code hash, so a new version would
  ask for the keychain password once per secret. `install.sh` avoids that: it keeps the binary
  it replaces and moves every secret to the new one with `rekey-keychain-macos.sh`. If a move
  stops, run the command it prints; it goes on where it stopped.
- Building from source on macOS: `sh scripts/install-local-macos.sh` builds, signs with your
  Apple Development identity (Xcode creates one for any Apple account) and installs. Builds
  signed by the same team read the secrets without prompts, so later updates move nothing.
- Headless Linux without a Secret Service has no keychain: `cred add --secret-stdin` fails with a
  clear error and saves nothing; credentials without a secret still work. `doctor` tells you
  which case you are in.
- The Codex sandbox cannot reach the keychain: `cred show --reveal` and `cred exec` say so when
  `CODEX_SANDBOX` is set; run them outside the sandbox.

## Backups

- `rustymem backup <file>` writes a consistent copy of the database (`VACUUM INTO`) to a new
  file, readable only by you.
- `rustymem config set backup-dir <absolute folder>` turns on one automatic copy per day, taken at
  session start: `memory-YYYY-MM-DD.db`, dated in UTC. The newest `backup-keep` copies stay
  (30 by default); other files in the folder are never touched. `doctor` shows how many there are
  and the latest, and a failed backup is reported in the session index.
- To restore, quit the sessions that use memory and copy a backup over `memory.db`.

## Moving to a new machine or reinstalling

- `rustymem migrate export <file>` writes one new file with the whole database and every
  keychain secret. The secrets are encrypted with a passphrase (12 to 1024 characters; Argon2id
  and XChaCha20-Poly1305). If you lose the passphrase you lose the file: nothing can open it.
  The passphrase is typed without echo (twice) or read from standard input with
  `--passphrase-stdin`; it is never an argument.
- `rustymem migrate import <file>` restores it on the new install, which must be empty. With
  `--replace` a database that already holds data is replaced, after a copy of it is saved next to
  it as `memory-before-import-<unix seconds>.db`.
- A wrong passphrase and a damaged file give the same message (exit code 5) and change nothing.
- On macOS this also moves the secrets to a new build: export with the old binary, import with the
  new one. Keep the bundle as private as the keychain and delete it when done.
- Daily backups and `export` never contain secrets; only the bundle does.

## Data location

`memory.db` in the platform data folder (`~/Library/Application Support/rustymem-db`,
`~/.local/share/rustymem-db`, `%APPDATA%\rustymem-db\data`). The folder is created private to
your user.

## Development

`sh scripts/verify.sh` runs every gate: format, clippy pedantic, architecture tests, tests,
cargo-deny, cargo-audit, cargo-machete and docs. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

MIT.
