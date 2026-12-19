# rustymem-db

Long-term memory for Claude Code that costs as few tokens as possible.

Instead of loose Markdown files loaded into every session, memories live in one SQLite database.
Each session starts with a compact index (pinned rules plus topics with counts, about 3,000
characters by default; pinned rules are never cut). Claude fetches details only when a topic comes up, with full-text search
that ignores case and accents. Credentials keep their metadata in the database and their secrets
in the system keychain.

> **Status:** tested and in daily use on macOS only. Nobody has run it on a real Linux or Windows
> machine yet. GitHub builds it there and runs the automated tests on every push (Linux: every
> quality gate; Windows: the tests and clippy). Those cover the database, search, settings, the
> command line, the hooks and the approval logic, with stand-in programs in place of the dialogs.
> They do not cover the real keychains (Secret Service, Credential Manager), the real dialogs
> (zenity, kdialog, the Windows message box) or the installers. Expect rough edges there, and
> please open an issue if something breaks. Two newer parts are young even on macOS: the Touch ID
> approvals have been tried on one Mac, and `rustymem mcp` has been used by one real client so far
> (Claude Code on Debian 13, in a container without a keychain, where the Linux binary of the
> release ran fine).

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
| 50 | 5,541 (~1,386) | 0 | 1,842 (~461) | 36,937 (~9,235) |
| 200 | 22,548 (~5,637) | 0 | 1,859 (~465) | 149,025 (~37,257) |
| 500 | 22,548 (~5,637) | 300 | 1,859 (~465) | 374,203 (~93,551) |

How to read it:

- The rustymem index stays the same size as memories grow, because it lists topics with counts,
  not one line per memory. The full-text search reaches every memory, so none falls out of
  sight.
- Against auto memory with one index line per memory, the saving is about 900 tokens per
  session at 50 memories and about 5,200 from 200 on, where auto memory also stops showing
  memories.
- A hand-curated `MEMORY.md`, with one line per group of memories, can be as small as the
  rustymem index. The maintainer's own, 40 lines for 237 memory files, was about 4,300 bytes,
  close to the rustymem index for those memories.
- Reading one memory costs about the same both ways: the whole memory. rustymem adds a search
  first, one line per hit.
- The MCP mode (`rustymem mcp`, for clients other than Claude Code) adds its tool list, about
  890 bytes (~220 tokens) per session, whatever the size of the store; a client that also reads
  the index resource pays the index on top.

## Other clients (MCP)

Claude Code uses the command line and the hooks above, which is the cheapest way. Clients that
speak MCP instead (Cursor, Claude Desktop, Codex and other agents) can run `rustymem mcp`, the
same binary and database:

- Four tools, `find`, `show`, `add` and `append`, and the session index as the resource
  `rustymem://index`. The tool list a client keeps in context is about 890 bytes (~220 tokens).
- Memories only: the server has no access to credentials or secrets, by construction. Use
  `cred exec` from a terminal for those.
- Register it in the client as the command `rustymem` with the argument `mcp`; for Codex, in
  `~/.codex/config.toml`:

  ```toml
  [mcp_servers.rustymem]
  command = "rustymem"
  args = ["mcp"]
  ```

- `rustymem config set mcp off` makes it refuse to serve.

## How it compares

| | rustymem-db | `CLAUDE.md` / `AGENTS.md` in Git | Claude Code auto memory | Typical MCP memory server |
| --- | --- | --- | --- | --- |
| What a session loads | A compact index (~465 tokens) whatever the number of memories | The whole file | `MEMORY.md`, first 200 lines or 25 KB | The tool list; memories on request |
| Finding one fact | Full-text search, one line per hit | Read the file | Read the topic file | Search tool (often semantic, needs embeddings) |
| Scope | One store for every project and agent on the machine | One repository | One project | One server |
| Shared and reviewed by a team | No | Yes: history, review, permissions | No | Depends on the server |
| Secrets | Keychain; used without being shown, bound to their own host, ssh and HTTPS with pinned destinations, approvals every time or for a while, and a seal that notices database edits | Must never be there | Must never be there | Usually not handled |
| Needs | One binary | Git | Nothing | Often a runtime, a database or an embedding API |

Use both: rules the team shares belong in the repository, where Git gives them history and review.
Personal facts, how your machines are set up and what you learned last week belong in a memory that
follows you across projects and agents and costs little to load, without filling commits with
notes.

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
   release as the binary, so it catches a broken download, not a tampered release. The release
   archives carry a signed build provenance (GitHub artifact attestations, Sigstore): Linux and
   Windows from 0.4.0, macOS from 0.5.0. To check that an archive was built by this repository's
   workflows, download it and run
   `gh attestation verify rustymem-<target>.tar.gz --repo joelnicolastorello/rustymem-db`.
   GitHub's macOS runners are often unavailable; when the macOS workflow cannot run, the maintainer
   builds those two archives on a Mac (`scripts/release-macos.sh`). They then have the checksum
   only, and `gh attestation verify` fails for them.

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

Memories and secrets are kept apart. Memories are text in SQLite that the assistant reads.
Secrets live only in the system keychain: never in the database, logs, exports, backups or the
MCP server. The rule from 0.5.0: **the assistant can use a secret, never read it, and nobody but
you can see one.**

- **Using without reading.** `cred exec NAME --env VAR -- PROGRAM` gives the secret to one
  program, never to a shell, and prints that program's output with the secret replaced by
  `********`. It refuses shells, interpreters, wrappers and programs that print their environment
  (`sh`, `python`, `env`, `printenv`, `sudo`, `xargs` and others), also behind `sshpass`.
  `--stdin` writes the secret to the program's standard input instead, for `sudo -S`.
- **Logging in without choosing the program** (0.6.0). `rustymem ssh NAME -- COMMAND` runs one
  command on the credential's stored host. rustymem builds the whole ssh command line (stored
  host, port and user, no configuration file, so no `ProxyCommand`, `LocalCommand` or
  `Match exec`; no keys, agents or forwardings); only the remote command is yours. From 0.8.0
  ssh asks rustymem itself for the password (`SSH_ASKPASS`) over a private socket that answers
  one login prompt once, so the password is in no variable, argument or file and sshpass is not
  needed. The child gets a minimal environment, and the output hides the password (Linux and
  macOS; not Windows).
- **Pinned host keys** (0.8.0). `cred pin NAME` reads the host's keys and prints their
  fingerprints for you to compare; from then on `rustymem ssh` accepts no other key, so a
  machine that takes the host's address cannot collect the password. Changing pins asks you.
- **HTTPS without choosing the program** (0.8.0). `rustymem http NAME PATH` sends one request to
  `https://` plus the stored host and port, with the secret as a bearer token, basic
  authentication or a named header (`--auth`). It goes through the system curl configured on its
  standard input: no curlrc, no proxy variables, no redirects, HTTPS only. The reply hides the
  secret.
- **Strict mode** (0.8.0). `config set exec off` turns `cred exec` off, so secrets reach only
  `rustymem ssh` and `rustymem http`, where rustymem picks the program and the destination.
  Turning it back on asks you.
- **Credentials bound to their host** (0.6.0). `cred add NAME ... --bound` or
  `cred bind NAME on` keeps a secret to its stored destination: `cred exec` refuses it, only
  `rustymem ssh` uses it, and its host, port, user and kind can no longer change. So a tricked
  assistant cannot send the password anywhere else, whatever text it read. Binding needs a host
  and asks nobody; `cred bind NAME off` always asks you.
- **Seeing is for you only.** `cred show --reveal` prints only to a terminal; through a pipe or a
  file, where an assistant reads, it refuses. Printing a secret, `migrate export` and turning
  approvals off always ask you, even with approvals off.
- **On macOS you answer with Touch ID**, or your login password when there is no finger. The
  system draws that prompt, so no program can click or type the answer, and someone else at your
  computer cannot pass it. Without a window session (over SSH) the request is refused. On Linux
  and Windows the question is a system dialog, else the terminal: weaker, because a program can
  click a dialog or type at a terminal it owns.
- **Approvals for `cred exec`, `ssh` and `http`** (`reveal-confirm`, on by default from 0.5.0;
  an installation made before keeps the `off` it had) ask before each use, naming the whole
  command. Turn them on with `rustymem config set reveal-confirm on`; turning them off asks you.
- **Every time, or for a while: your choice** (0.8.0). `approval-window` is 0 by default, so
  every use asks (one Touch ID each time). With `config set approval-window 30`, one approval
  covers the same credential and action for 30 minutes (at most 480). Printing a secret,
  bundles, handovers and every change that weakens a rule still ask each time. Lengthening the
  window asks you; shortening it does not.
- **The seal** (0.8.0). Run `rustymem cred seal` once (it asks you). A key that only rustymem
  can read from the keychain then seals the approval settings, each credential's destination,
  binding and pins, and the log, and chains every log entry to the one before it. If a program
  edits the database file, `doctor` says the seal is broken. Until you run `cred seal` again,
  every use of a secret asks and `cred exec` is off. `cred log --verify` checks the chain. A
  program running as you can still delete the key and the sealed rows together; the database
  then looks never sealed and `doctor` says "not sealed". Reinstalling hands the seal over:
  run `cred seal` with the new build (`install-local-macos.sh` does).
- **Check what happened**: `rustymem cred log` lists every request for a secret (time,
  credential, command, given, approved, denied or refused for lack of a way to ask). Requests
  refused before anyone was asked (a pipe, a refused program) are not listed.
- **What this does not stop.** These measures stop an assistant that is tricked or careless and a
  person at your computer; they are not a sandbox. A program running as you can still tell an
  allowed program to leak a secret in a changed form (psql's `\!`, an ssh `ProxyCommand`, a server
  that echoes headers; the mask catches the secret only as it is), edit the database (without the
  seal, nothing notices; with it, the change shows and approvals tighten), read the Linux Secret
  Service while it is unlocked, or delete keychain items (macOS asks before reading an item, not
  before deleting it). On macOS rustymem is signed with the
  hardened runtime from 0.6.0, so `DYLD_INSERT_LIBRARIES` cannot load code into it. Against an
  assistant that sets out to do these things, run it in a sandbox without keychain access. Store only what you would let an assistant use: development and lab credentials, test
  API keys, low-risk accounts; never banking, payment or recovery credentials.
- **Memories come back in every session.** The index loaded at each session start is built from
  the database, and `show` and `find` print stored text. A memory that copied a web page, issue,
  e-mail or file with hidden instructions brings those instructions into every later session.
  rustymem marks stored text as data in its output (one line in the index, and before what `show`
  and `find` print, not in `--json`), and the `save` skill tells the assistant to write facts in
  its own words and never copy instructions into a memory. That is a hint to the assistant, not a
  guarantee: review pinned memories now and then (`rustymem list --pinned`) and remove what you
  did not ask for.
- Daily backups and `export` never contain secrets. `migrate export` does, sealed with your
  passphrase; keep that file as private as the keychain.
- Found a vulnerability? Report it privately as [SECURITY.md](SECURITY.md) explains, never in a
  public issue.

## Assistant in a sandbox (`rustymem agent`)

The strongest setup needs no root: run the assistant in its sandbox without access to the
database, and let `rustymem agent`, running as you outside the sandbox, answer it over a Unix
socket only you can open (macOS and Linux). The sandboxed `rustymem` sends each command there.
Through the agent the assistant gets memory commands, credential metadata, `cred bind` and
`rustymem ssh` with **bound** credentials only; `cred exec`, `cred rm`, `migrate`, `export`,
`import`, `backup`, `config set` and `--db` are refused. Approvals still ask you (Touch ID on
macOS).

1. Start the agent and keep it running: `sh scripts/agent-service.sh install` sets up a
   `launchd` agent on macOS or a `systemd --user` service on Linux (`remove`, `restart` and
   `status` too), or run `rustymem agent` yourself.
2. Bind the credentials the assistant may use: `rustymem cred bind NAME on`.
3. Claude Code, in `~/.claude/settings.json` (macOS paths; on Linux the folder is
   `~/.local/share/rustymem-db`):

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

The `permissions` rules matter: Claude's Read and Edit tools run outside the sandbox. Hooks and
MCP servers also run outside it, so they reach the database directly, as before.

Claude Code's macOS sandbox lets commands reach the keychain service. From 0.7.0 each secret
answers only to the exact rustymem binary that holds it (its code hash), so a program the
assistant builds, even one signed with your developer identity, gets a password prompt instead
(decision 0024). In permission rules an absolute path starts with `//` (`Read(//Users/...)`);
`~/` works too.

On Linux, Claude Code's sandbox blocks Unix sockets and ignores `allowUnixSockets`; the agent is
reached only with `"network": {"allowAllUnixSockets": true}`, and inside a container also
`"enableWeakerNestedSandbox": true` (weaker, as its name says). `allowAllUnixSockets` also opens
the session bus, through which a sandboxed program could ask the Secret Service for any secret
while it is unlocked: add the bus socket (`/run/user/UID/bus`) to `denyRead` and check it on your
system.

Tried inside real Claude Code sandboxes with these settings: on macOS (2.1.337) memory search and
`rustymem ssh` with a bound credential worked through the agent, and an open credential,
`cred exec`, the database file, the backup folder and `rustymem` without the agent were refused;
on Debian 13 in an LXC container (2.1.347) the same, with the two Linux settings above. The bus
socket rule is not tried yet.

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
7. Optional, in your `CLAUDE.md`: "Look up hosts and credentials with `rustymem find` before
   asking me, and log in with `rustymem cred exec <name> --env VAR -- <program>`."

## Uninstall

`claude plugin uninstall rustymem-db@rustymem-db`, then delete the binary and, if you want, the
database folder below. Secrets stay in the keychain under the service `rustymem-db` until you
remove them with `rustymem cred rm <name>` or the system keychain app.

## What the plugin does

| Part | Effect |
| --- | --- |
| `SessionStart` hook | Prints the index: a line that marks stored text as data, pinned memories, the names kept for the folder it started in, topics, a one-line cheat sheet. Runs again after compaction. Takes the daily backup when a backup folder is set. If the database cannot be read, it prints one line saying memory is unavailable, so Claude can tell you. |
| `Stop` hook | Reads the session transcript incrementally and counts work (edit tools and shell commands that are not read-only); it never blocks or prints. |
| `UserPromptSubmit` hook | After 15 work calls since the last memory save, adds a short note as context asking Claude to save what matters (at most 3 per session). `SessionStart` does the same after a compaction. Saves are `add`, `append`, `edit`, `cred add` and `import`; reads such as `cred show --reveal` do not count. |
| `save` skill | `/rustymem-db:save`: what deserves saving and how to do it with few tokens. |
| `bin/rustymem` | Puts the command on the Bash tool's PATH. |

## Commands

| Command | Purpose |
| --- | --- |
| `index [--here PATH]` | The session index; `--here` adds the names kept for the topic that matches a folder. |
| `find <words> [-t topic] [-n count]` | One line per hit, memories and credentials, after a line that marks stored text as data. |
| `show <name>...` | Whole memories, after the same line; each one counts as a read. |
| `list [--pinned \| --archived \| -t topic \| --unused [--days N]]` | One line per memory; `--unused` lists unpinned memories not read or updated for N days (1..3650, default 60), oldest first. |
| `add <name> -t topic -k kind -d line [-b body \| -b -] [--pin] [--replace]` | New memory; `-b -` reads standard input. |
| `append <name> <text \| ->` | Adds a paragraph without rewriting the body. |
| `edit <name> [-d] [-b] [-t] [-k] [--pin \| --unpin]` | Changes fields. |
| `rm <name> [--purge]`, `restore <name>` | Archive, delete for good, bring back. |
| `topics [show <topic> \| set <topic> <description>]` | Topics. |
| `cred add\|show\|list\|rm` | Credentials; `--secret-stdin` stores (piped, or typed without echo at a terminal), `show --reveal` prints only the secret, only to a terminal and after your approval. |
| `cred log [-n N]` | The newest requests for secrets (1..50, default 20); never a secret. |
| `cred exec <name> [--env VAR \| --stdin] -- <program> [args]` | Runs a program with the secret in `VAR` (default `RUSTYMEM_SECRET`) or, with `--stdin`, on its standard input; no shell, nothing on the command line, and the secret hidden as `********` in its output. Refuses shells, interpreters, wrappers and environment printers. Exits with the program's code. Other processes of your user can read a running program's environment. |
| `cred bind <name> on\|off` | `on` keeps the secret to the stored host: only `rustymem ssh` uses it and its host, port, user and kind stay as they are; `off` always asks you. `cred add --bound` binds while saving. |
| `ssh <name> -- <command> [args]` | Runs one command on the credential's own host over ssh with its password, through a command line rustymem builds; you choose only the remote command. Exits with the command's code. |
| `cred pin <name> [--keys-stdin \| --clear]` | Pins the host's ssh keys (read with ssh-keyscan, or given), prints their fingerprints; `rustymem ssh` then accepts no other. Changing pins asks you. |
| `http <name> <path> [--method M] [--header 'N: v']... [--auth bearer\|basic\|header=NAME] [--data-stdin]` | One HTTPS request to the credential's own host with its secret; exits with curl's code (22 for an HTTP error). |
| `cred seal`, `cred log --verify` | Seal the security settings as yours (asks you); check the log chain. |
| `mcp` | Serves memories (never credentials) to MCP clients over standard input and output; see Other clients. |
| `config [get \| set <key> <value>]` | `autosave on\|off`, `autosave-threshold 5..1000`, `autosave-limit 0..20`, `index-budget 500..9000`, `backup-dir off\|<absolute folder>`, `backup-keep 1..365`, `reveal-confirm on\|off` (default `on`; see Security model), `mcp on\|off` (default `on`), `exec on\|off` (default `on`; `off` is the strict mode), `approval-window 0..480` (minutes; default `0`, ask every time). |
| `import <dir> [--map file] [--dry-run] [--replace]`, `export <dir>` | Markdown in and out; exports never contain secrets and go into a new or empty folder. |
| `backup <file>` | A consistent copy of the database in a new file. |
| `migrate export <file>`, `migrate import <file> [--replace]` | The whole installation (database and keychain secrets) in one file sealed with a passphrase; see Moving to a new machine. |
| `doctor` | Database, schema, a real keychain round trip (store, read, delete), on macOS the signature of the binary (team or ad-hoc), the seal and the log chain, index size and backups; warns when the index uses 90 % of its budget or the newest daily backup is over two days old. |

Global options: `--db <path>` (or `RUSTYMEM_DB`) and `--json`. Kinds: `user`, `feedback`,
`project`, `reference`. Exit codes: 0 ok, 1 failure, 2 usage, 3 not found, 4 already exists,
5 invalid input or an unusable migration bundle, 6 a secret not handed out (refused, not approved, not a terminal or a refused program). Hooks always exit 0 so a broken database never blocks a session; the session
start hook says so in its output instead.

## Why it saves tokens

- The index shows descriptions only, trimmed to a budget, never bodies.
- Search answers with one line per hit; Claude opens only what it needs.
- `append` and `edit` send only the change, never the whole memory again.
- Plain text output by default; JSON only with `--json`.

## Keychain notes

- macOS Keychain, Windows Credential Manager and the Linux Secret Service are supported.
- No keychain password prompt in normal use (the approval dialog of the Security model is
  separate). On macOS every build is signed ad hoc, so the keychain knows it only by its code
  hash: no other program reads the secrets without a prompt, but a new version must take them
  over. `install.sh` and `install-local-macos.sh` do it before replacing the binary: the
  installed one hands every secret to the new one (`cred handover`, one Touch ID approval; from
  0.6 and older, `rekey-keychain-macos.sh` moves them without asking). If a move stops, nothing
  is replaced; run the command it prints, it goes on where it stopped.
- Building from source on macOS: `sh scripts/install-local-macos.sh` builds, signs ad hoc with
  the hardened runtime, moves the secrets and installs. `RUSTYMEM_SIGN_IDENTITY` signs with an
  identity instead, which every build of that identity can then read (weaker).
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
