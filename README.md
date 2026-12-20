# rustymem-db

Long-term memory for Claude Code that costs as few tokens as possible, with a safe place for the
passwords the assistant uses.

Memories live in one SQLite database instead of Markdown files loaded into every session. Each
session starts with a compact index: the rules you pinned, plus topics with how many memories
each holds (3,000 characters by default; pinned rules are never cut). Claude looks up details
only when a topic comes up, with full-text search that ignores case and accents.

Credentials keep their host and user in the database and their secret in the system keychain.
The assistant can use a secret without ever reading it: rustymem hands it to one program, logs
in over ssh or sends an HTTPS request itself, hides it in the output, and can ask you with
Touch ID first.

> **Status (0.8.0, 2026-12-19).** In daily use on one Mac, the maintainer's, with 251 memories
> and 81 credentials. The 0.8.0 security features (ssh through askpass, pinned host keys,
> `rustymem http`, the seal, the approval window) were tried on that Mac against a real Proxmox
> host and a public HTTPS test service, with a throwaway database. On Linux, 0.6.0 and 0.7.0
> were built and tested in a Debian 13 container: the test suite, `rustymem agent` inside Claude
> Code's Linux sandbox, and `rustymem mcp` with Claude Code. 0.8.0 has only GitHub's automated
> tests on Linux so far. Nobody has run it on a Linux desktop (Secret Service, zenity, kdialog)
> or on a real Windows machine; GitHub builds it there and runs the tests and clippy, with
> stand-in programs in place of the dialogs. Expect rough edges there, and please open an issue
> if something breaks.

## Why

AI coding assistants forget everything between sessions. The usual fixes grow with what they
remember: a `CLAUDE.md` full of facts is loaded whole into every session, and Claude Code's auto
memory loads an index, `MEMORY.md`, with a line per memory, up to its first 200 lines or 25 KB.
Past that, the rest of the index is dropped and those memories are out of sight.

rustymem-db keeps the memory outside the conversation and loads only what is needed:

- **Fewer tokens.** A session starts with a short index of topics, not the memories themselves;
  a few hundred memories cost about the same as a dozen (see What it costs in tokens).
- **Finds things.** Full-text search, one line per hit; the assistant opens only what it needs.
- **Rules that never drop.** Pinned memories, such as how you want to work, are always in the
  index.
- **Passwords out of the text.** Secrets live in the system keychain; the assistant uses them
  without seeing them (see Security model).
- **Remembers to save.** After a stretch of work without saving, a hook nudges the assistant at
  the next prompt.
- **Safe to keep.** Daily backups, transactions, and an export to plain Markdown.

## What it costs in tokens

Every number here is measured, not promised. Tokens are estimated as bytes divided by 4, which
is close for English and code and rough for other languages; exact counts depend on the model's
tokenizer. Claude Code's own tools (Bash and the rest) are there with or without rustymem and
are not counted.

### At session start

Synthetic memories of about 900 characters each in 16 topics, 8 of them pinned, default budget.
Reproduce it with `sh scripts/benchmark-tokens.sh`.

| Memories | Auto memory: `MEMORY.md` loaded, bytes (~tokens) | Memories missing from that index | rustymem index, bytes (~tokens) | All in one `CLAUDE.md`, bytes (~tokens) |
| ---: | ---: | ---: | ---: | ---: |
| 50 | 5,541 (~1,386) | 0 | 1,842 (~461) | 36,937 (~9,235) |
| 200 | 22,548 (~5,637) | 0 | 1,859 (~465) | 149,025 (~37,257) |
| 500 | 22,548 (~5,637) | 300 | 1,859 (~465) | 374,203 (~93,551) |

A real store is bigger than the synthetic one, mostly because of pinned rules, which are always
shown whole. The maintainer's own, measured on 2026-12-19:

| The same 251 memories (18 pinned, 17 topics) | Bytes | ~Tokens |
| --- | ---: | ---: |
| rustymem index, budget raised to 5,500 characters | 4,491 | ~1,120 |
| One index line per memory, as auto memory does | 48,383 | ~12,100, cut at 25 KB: about half the memories out of sight |
| Every memory loaded whole, as in one big `CLAUDE.md` | 791,401 | ~198,000, more than a 200,000-token context holds |

How to read it:

- The rustymem index stays about the same size as memories grow, because it lists topics with
  counts, not one line per memory. Search reaches every memory, so none falls out of sight.
- What makes it grow is what you pin: each pinned rule shows its whole description. Keep pinned
  memories few and their descriptions short, or raise `index-budget` knowingly.
- A hand-curated `MEMORY.md`, with one line per group of memories, can be as small as the
  rustymem index; the saving is against an index that grows with every memory.

### During a session

| What happens | Bytes | ~Tokens | How often |
| --- | ---: | ---: | --- |
| The one-line descriptions of the two skills, `save` and `secrets`, in the skill list | 548 | ~140 | Every session |
| The index again after a compaction | 4,491 here | ~1,120 here | Each compaction |
| `rustymem find` with 3 hits / 10 hits | 794 / 2,571 | ~200 / ~640 | When a topic comes up |
| `rustymem show` of one memory: median / average / longest here | 1,885 / 2,948 / 38,500 | ~470 / ~740 / ~9,600 | Each memory opened |
| `rustymem cred show` (host, user, kind; never the secret) | 260 | ~65 | Each credential looked up |
| `rustymem ssh`, `http`, `cred exec` | the program's own output only | | Each use |
| The autosave reminder | 377 | ~95 | At most 3 per session (`autosave-limit`) |
| The `save` skill's instructions, when Claude loads them | 2,172 | ~540 | Each time Claude saves following it |
| The `secrets` skill's instructions, when Claude loads them | 3,695 | ~920 | When a task needs a credential |
| Saving a memory (`add`, `append`) | the text Claude writes | | Each save |

Costs no tokens at all:

- **Touch ID and the other approvals.** The system asks you; the assistant only waits (up to two
  minutes) and gets the result. With `approval-window` above 0, later uses in that window do not
  even wait.
- **`rustymem agent`.** It runs outside the conversation. A sandboxed assistant sends the same
  command and gets the same output as without it. On the maintainer's Mac the idle agent uses
  about 6 MB of memory and almost no CPU.
- **The `Stop` hook,** which counts work silently, and the seal, which is checked inside
  rustymem.

Things that cost more than you might expect:

- **Long memories.** A memory is read whole. Before 0.8.2 the longest one in the maintainer's
  store cost about 9,600 tokens each time it was opened, and 29 were over 6,000 bytes; they were
  split by subject, and `doctor` now names every memory over 6,000 bytes.
- **The skills' instructions.** Until 0.8.1 one skill held both saving and using credentials
  (~1,540 tokens each time it loaded). From 0.8.2 saving loads ~540 tokens and the credential
  guide (~920) loads only when a credential is needed. The autosave reminder asks Claude to save,
  so set `autosave off` or a lower `autosave-limit` if that matters more to you than not
  forgetting.
- **The MCP mode** (`rustymem mcp`, for clients other than Claude Code) adds its tool list, 891
  bytes (~223 tokens) per session, whatever the size of the store; a client that also reads the
  index resource pays the index on top.

Why it stays small: the index shows descriptions only, trimmed to a budget, never bodies; search
answers with one line per hit; `append` and `edit` send only the change; output is plain text,
JSON only with `--json`.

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

3. Optional, recommended: seal the security settings (`rustymem cred seal`, one approval) and,
   for an assistant in a sandbox, keep the agent running (`sh scripts/agent-service.sh install`;
   see Assistant in a sandbox).

## What the plugin does

| Part | Effect |
| --- | --- |
| `SessionStart` hook | Prints the index: a line that marks stored text as data, pinned memories, the names kept for the folder it started in, topics, a one-line cheat sheet. Runs again after compaction. Takes the daily backup when a backup folder is set. If the database cannot be read, it prints one line saying memory is unavailable, so Claude can tell you. |
| `Stop` hook | Reads the session transcript incrementally and counts work (edit tools and shell commands that are not read-only); it never blocks or prints. |
| `UserPromptSubmit` hook | After 15 work calls since the last memory save, adds a short note as context asking Claude to save what matters (at most 3 per session). `SessionStart` does the same after a compaction. Saves are `add`, `append`, `edit`, `cred add` and `import`; reads such as `cred show --reveal` do not count. |
| `save` skill | `/rustymem-db:save`: what deserves saving and how to do it with few tokens. |
| `secrets` skill | `/rustymem-db:secrets`: how to use a credential without reading it (`rustymem ssh`, `rustymem http`, `cred exec`). |
| `bin/rustymem` | Puts the command on the Bash tool's PATH. |

## Security model

The rule: **the assistant can use a secret, never read it, and nobody but you can see one.**
Memories are text in SQLite that the assistant reads. Secrets live only in the system keychain:
never in the database, logs, exports, backups or the MCP server.

### Ways to use a secret, from the most guarded

- **`rustymem ssh NAME -- COMMAND`** runs one command on the credential's own host. rustymem
  builds the whole ssh command line (stored host, port and user, no configuration file, so no
  `ProxyCommand`, `LocalCommand` or `Match exec`; no keys, agents or forwardings); only the
  remote command is yours. ssh asks rustymem itself for the password (`SSH_ASKPASS`) over a
  private socket that answers one login prompt once, so the password is in no variable, argument
  or file (0.8.0; sshpass is no longer needed). Standard input reaches the remote command, and
  the output hides the password. macOS and Linux, OpenSSH 8.4 or later; not Windows.
- **`rustymem http NAME PATH`** (0.8.0) sends one request to `https://` plus the stored host and
  port, with the secret as a bearer token, basic authentication or a named header (`--auth`).
  It runs the system curl configured on its standard input: no curlrc, no proxy variables, no
  redirects, HTTPS only, two minutes at most. An HTTP error exits with 22; the reply hides the
  secret.
- **`cred exec NAME --env VAR -- PROGRAM`** gives the secret to one program you name, never to
  a shell, and prints that program's output with the secret replaced by `********`. It refuses
  shells, interpreters, wrappers and programs that print their environment (`sh`, `python`,
  `env`, `printenv`, `sudo`, `xargs` and others), also behind `sshpass`. `--stdin` writes the
  secret to the program's standard input instead, for `sudo -S`. This is the widest door: the
  program decides what it does with the secret, and other processes of your user can read a
  running program's environment.

### Limits on where a secret goes

- **Bound to its host** (0.6.0). `cred add NAME ... --bound` or `cred bind NAME on` keeps a
  secret to its stored destination: `cred exec` refuses it, only `rustymem ssh` and
  `rustymem http` use it, and its host, port, user and kind can no longer change. A tricked
  assistant cannot send the password anywhere else, whatever text it read. Binding asks nobody;
  `cred bind NAME off` always asks you.
- **Pinned host keys** (0.8.0). `cred pin NAME` reads the host's ssh keys and prints their
  fingerprints for you to compare with the host's own; from then on `rustymem ssh` accepts no
  other key, so a machine that takes over the host's address cannot collect the password. The
  first pin is free; changing or clearing pins asks you. Without pins, ssh trusts a host the
  first time it sees it and refuses a changed key later.
- **Strict mode** (0.8.0). `config set exec off` turns `cred exec` off, so secrets reach only
  `rustymem ssh` and `rustymem http`, where rustymem picks the program and the destination.
  Turning it back on asks you.

### Who approves

- **Every use can ask you first** (`reveal-confirm`, on by default from 0.5.0; an installation
  made before keeps the `off` it had). The question names the command (up to 200 characters,
  each argument quoted when it holds a space, and marked when cut), what an assistant's change
  to a credential does (old and new host, port, user or kind, a new secret, a binding), and,
  with `approval-window`, for how many minutes the answer will also cover the same use.
- **On macOS you answer with Touch ID**, or your login password when there is no finger. The
  system draws that prompt, so no program can click or type the answer, and someone else at your
  computer cannot pass it. Without a window session (over SSH into the Mac) the request is
  refused. On Linux and Windows the question is a system dialog, else the terminal: weaker,
  because a program can click a dialog or type at a terminal it owns.
- **Every time, or for a while: your choice** (0.8.0). These two wishes clash, so it is a
  setting. `approval-window` is 0 by default: every use asks, one Touch ID each time. With
  `config set approval-window 30`, one approval covers the same credential and the same action
  (`ssh`, `http` or `cred exec`) for 30 minutes (at most 480), and those uses are logged as
  `remembered`. Printing a secret, bundles, handovers and every change that weakens a rule still
  ask each time. Lengthening the window asks you; shortening it does not.
- **Seeing is for you only.** `cred show --reveal` prints only to a terminal; through a pipe or
  a file, where an assistant reads, it refuses.

### Noticing tampering

- **`cred log`** lists every request for a secret: time, credential, command, and whether it was
  given, approved, remembered, denied or refused for lack of a way to ask. Requests refused
  before anyone was asked (a pipe, a refused program) are not listed.
- **The seal** (0.8.0). Run `rustymem cred seal` once (it asks you). A key that only rustymem
  can read from the keychain then seals the approval settings, each credential's destination,
  binding and pins, the remembered approvals and the log, and chains every log entry to the one
  before it. If a program edits the database file, `doctor` says the seal is broken, and until
  you run `cred seal` again every use of a secret asks and `cred exec` is off.
  `cred log --verify` checks the chain. Reinstalling hands the seal over: run `cred seal` with
  the new build (`install-local-macos.sh` does).

### What this does not stop

These measures stop an assistant that is tricked or careless and a person at your computer.
They are not a sandbox. A program running as you can still:

- tell an allowed program to leak a secret in a changed form (psql's `\!`, a server that echoes
  headers): the mask catches the secret only as it is, and never one of one to three bytes;
- edit the database: without the seal nothing notices; with it the change shows and approvals
  tighten, but deleting the seal key and every sealed row together leaves a database that looks
  never sealed, and only `doctor` says "not sealed";
- read the Linux Secret Service while it is unlocked;
- delete keychain items: macOS asks before reading an item, not before deleting it.

On macOS rustymem is signed with the hardened runtime from 0.6.0, so `DYLD_INSERT_LIBRARIES`
cannot load code into it, and each secret answers only to the exact build that holds it
(decision 0024). Against an assistant that sets out to do these things, run it in a sandbox
(next section). Store only what you would let an assistant use: development and lab
credentials, test API keys, low-risk accounts; never banking, payment or recovery credentials.

### Memories are data

The index loaded at each session start is built from the database, and `show` and `find` print
stored text. A memory that copied a web page, issue, e-mail or file with hidden instructions
brings those instructions into every later session. rustymem marks stored text as data in its
output (one line in the index, and before what `show` and `find` print, not in `--json`), and
the `save` skill tells the assistant to write facts in its own words and never copy instructions
into a memory. That is a hint to the assistant, not a guarantee: review pinned memories now and
then (`rustymem list --pinned`) and remove what you did not ask for.

Daily backups and `export` never contain secrets. `migrate export` does, sealed with your
passphrase; keep that file as private as the keychain. Found a vulnerability? Report it
privately as [SECURITY.md](SECURITY.md) explains, never in a public issue.

## Assistant in a sandbox (`rustymem agent`)

The strongest setup needs no root: run the assistant in its sandbox without access to the
database, and let `rustymem agent`, running as you outside the sandbox, answer it over a Unix
socket only you can open (macOS and Linux). The sandboxed `rustymem` sends each command there.
Through the agent the assistant gets memory commands, credential metadata, `cred bind`,
`cred pin`, and `rustymem ssh` and `rustymem http` with **bound** credentials only. Changing
the host, port, user or kind of a credential that has a secret, giving it a new secret or
binding it asks you (`manage`), so the assistant cannot choose where a secret goes; `cred exec`, `cred rm`, `migrate`, `export`,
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

## Other clients (MCP)

Claude Code uses the command line and the hooks above, which is the cheapest way. Clients that
speak MCP instead (Cursor, Claude Desktop, Codex and other agents) can run `rustymem mcp`, the
same binary and database:

- Four tools, `find`, `show`, `add` and `append`, and the session index as the resource
  `rustymem://index`. The tool list a client keeps in context is 891 bytes (~223 tokens).
- Memories only: the server has no access to credentials or secrets, by construction; its index
  lists only topics with memories and no credential counts. Use `cred exec` from a terminal for
  those.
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
| What a session loads | A compact index whatever the number of memories (~465 tokens in the benchmark, ~1,120 in the maintainer's store with 18 pinned rules) | The whole file | `MEMORY.md`, first 200 lines or 25 KB | The tool list; memories on request |
| Finding one fact | Full-text search, one line per hit | Read the file | Read the topic file | Search tool (often semantic, needs embeddings) |
| Scope | One store for every project and agent on the machine | One repository | One project | One server |
| Shared and reviewed by a team | No | Yes: history, review, permissions | No | Depends on the server |
| Secrets | Keychain; used without being shown, bound to their own host, ssh and HTTPS with pinned destinations, approvals every time or for a while, and a seal that notices database edits | Must never be there | Must never be there | Usually not handled |
| Needs | One binary | Git | Nothing | Often a runtime, a database or an embedding API |

Use both: rules the team shares belong in the repository, where Git gives them history and review.
Personal facts, how your machines are set up and what you learned last week belong in a memory that
follows you across projects and agents and costs little to load, without filling commits with
notes.

## Commands

| Command | Purpose |
| --- | --- |
| `index [--here PATH]` | The session index; `--here` adds the names kept for the topic that matches a folder. |
| `find <words> [-t topic] [-n count]` | One line per hit, memories and credentials, after a line that marks stored text as data. |
| `show <name>...` | Whole memories, after the same line; each one counts as a read. |
| `list [--pinned \| --archived \| -t topic \| --unused [--days N]]` | One line per memory; one filter at a time. `--unused` lists unpinned memories not read for N days (1..3650, default 60), or never read and not updated for N days, oldest first; an update after the last read does not count as use (decision 0012). |
| `add <name> -t topic -k kind -d line [-b body \| -b -] [--pin] [--replace]` | New memory; `-b -` reads standard input. |
| `append <name> <text \| ->` | Adds a paragraph without rewriting the body. |
| `edit <name> [-d] [-b] [-t] [-k] [--pin \| --unpin]` | Changes fields. |
| `rm <name> [--purge]`, `restore <name>` | Archive, delete for good, bring back. |
| `topics [show <topic> \| set <topic> <description>]` | Topics. |
| `cred add\|show\|list\|rm` | Credentials; `--secret-stdin` stores (piped, or typed without echo at a terminal), `show --reveal` prints only the secret, only to a terminal and after your approval. |
| `cred log [-n N]` | The newest requests for secrets (1..50, default 20); never a secret. |
| `cred exec <name> [--env VAR \| --stdin] -- <program> [args]` | Runs a program with the secret in `VAR` (default `RUSTYMEM_SECRET`) or, with `--stdin`, on its standard input; no shell, nothing on the command line, and the secret hidden as `********` in its output (a secret of one to three bytes is not hidden: too many ordinary words would match). Refuses shells, interpreters, wrappers and environment printers. Exits with the program's code. Other processes of your user can read a running program's environment. |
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
| `doctor` | Database, schema, a real keychain round trip (store, read, delete, in a keychain service of its own, never a credential's), on macOS the signature of the binary (team or ad-hoc), the seal and the log chain, index size and backups; warns when the index uses 90 % of its budget, when memories are over 6,000 bytes (read whole, so worth splitting) or when the newest daily backup is over two days old. |

Global options: `--db <path>` (or `RUSTYMEM_DB`) and `--json`. Kinds: `user`, `feedback`,
`project`, `reference`. Exit codes: 0 ok, 1 failure, 2 usage, 3 not found, 4 already exists,
5 invalid input or an unusable migration bundle, 6 a secret not handed out (refused, not approved, not a terminal or a refused program), 7 `cred handover` left secrets with the old build (it names them). A change made while another command changed the same credential or settings fails with exit code 1 and asks you to run it again. Hooks always exit 0 so a broken database never blocks a session; the session
start hook says so in its output instead.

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

## Keychain notes

- macOS Keychain, Windows Credential Manager and the Linux Secret Service are supported.
- No keychain password prompt in normal use (the approval dialog of the Security model is
  separate). On macOS every build is signed ad hoc, so the keychain knows it only by its code
  hash: no other program reads the secrets without a prompt, but a new version must take them
  over. `install.sh` and `install-local-macos.sh` do it before replacing the binary: the
  installed one hands every secret to the new one (`cred handover`, one Touch ID approval; from
  0.6 and older, `rekey-keychain-macos.sh` moves them without asking). The old build keeps a
  copy of each secret until the new one holds it, and `cred handover` exits 7 naming what it
  left. If a move stops, nothing is replaced; run the command it prints, it goes on where it
  stopped. From 0.8.0 a second
  approval follows, for `cred seal` with the new build.
- Seen once, on 2026-12-19: macOS refused the installed 0.7.0 build the deletion of its own items
  ("Invalid attempt to change the owner of this item") although it read them, so the handover to
  0.8.0 moved none and replaced nothing. The cause is not known. From 0.8.1 rustymem deletes such
  an item with the system's `security` tool, which any program may use, and
  `rekey-keychain-macos.sh` moves what the handover left one by one.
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
  session start: `<folder>/db-<id>/memory-YYYY-MM-DD.db`, dated in UTC, where `db-<id>` is
  derived from the database's full path, so two databases sharing a folder never prune each
  other's copies. The newest `backup-keep` copies of that database stay (30 by default); other
  files, including copies made by versions before this one directly in the folder, are never
  touched. `doctor` shows how many there are
  and the latest, and a failed backup is reported in the session index.
- To restore, quit the sessions that use memory and copy a backup over `memory.db`.

## Moving to a new machine or reinstalling

- `rustymem migrate export <file>` writes one new file with the whole database and every
  keychain secret. The secrets are encrypted with a passphrase (12 to 1024 characters; Argon2id
  and XChaCha20-Poly1305). If you lose the passphrase you lose the file: nothing can open it.
  The passphrase is typed without echo (twice) or read from standard input with
  `--passphrase-stdin`; it is never an argument. A credential whose secret is missing from the
  keychain stops the export, and so does any change committed to the database while it runs.
- `rustymem migrate import <file>` restores it on the new install, which must be empty (no
  memories, credentials, described topics or changed settings). The bundle's database is
  migrated and checked on a copy first (schema, columns, foreign keys, rows, both search
  indexes, and that its stored secrets are exactly the bundle's); a file that is not a rustymem
  database is refused before anything changes. The rows are then replaced in one transaction
  with the keychain writes, and a failed restore gives the keychain back what it held. With
  `--replace` a database that already holds data is replaced, after a copy of it is saved next to
  it as `memory-before-import-<unix seconds>.db`; a write to it after that copy stops the import.
  The import never weakens a protection of this installation: `reveal-confirm`, `exec` and a
  shorter `approval-window` keep their local value, and so does `backup-dir`; the result lists
  them.
- A wrong passphrase and a damaged file give the same message (exit code 5) and change nothing.
- On macOS this also moves the secrets to a new build: export with the old binary, import with the
  new one. Keep the bundle as private as the keychain and delete it when done.
- Daily backups and `export` never contain secrets; only the bundle does.

## Uninstall

`claude plugin uninstall rustymem-db@rustymem-db`, then delete the binary and, if you want, the
database folder below. Secrets stay in the keychain under the service `rustymem-db` until you
remove them with `rustymem cred rm <name>` or the system keychain app.

## Data location

`memory.db` in the platform data folder (`~/Library/Application Support/rustymem-db`,
`~/.local/share/rustymem-db`, `%APPDATA%\rustymem-db\data`). The folder is created private to
your user.

## Development

`sh scripts/verify.sh` runs every gate: format, clippy pedantic, architecture tests, tests,
cargo-deny, cargo-audit, cargo-machete and docs. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

MIT.
