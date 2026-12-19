# Changelog

## 0.8.2 (2026-12-19)

- The plugin's skill is split in two: `save` (looking up and saving, about 540 tokens when it
  loads, down from about 1,540) and `secrets` (using a credential without reading it, loaded only
  when a task needs one). The session index names both.
- `doctor` warns about memories longer than 6,000 bytes, which are read whole, naming the five
  longest; the `save` skill says to keep each memory under about 4,000 bytes and how to split one.

## 0.8.1 (2026-12-19)

- Fixed: when macOS refuses a build the deletion of its own keychain item ("Invalid attempt to
  change the owner of this item", seen on the maintainer's Mac going from 0.7.0 to 0.8.0),
  rustymem deletes it with the system's `security` tool, which any program may use. The
  handover to 0.8.0 had moved none of 81 secrets for this reason.
- Fixed: `install-local-macos.sh` installed the new build although `cred handover` had left
  secrets behind. `rekey-keychain-macos.sh` now reads the handover's report, moves what was left
  one by one with `cred exec --stdin`, and fails, so nothing is replaced, if any is still left.
- Fixed: the askpass test failed on Linux, where a connection closed with unread input is
  reset; the channel itself was right (it gives no answer then).
- README: a measured section on what rustymem costs in tokens (session start on the benchmark
  and on a real store of 251 memories, each command, the skill, the reminders, the agent), and
  the security model regrouped by how a secret is used, where it may go, who approves and how
  tampering shows.

## 0.8.0 (2026-12-19)

Decision 0025.

- `rustymem ssh` no longer uses sshpass. ssh asks rustymem itself for the password
  (`SSH_ASKPASS`) over a private one-time socket that answers one login prompt. The password is
  in no variable, argument or file, and standard input now reaches the remote command (macOS
  and Linux, OpenSSH 8.4 or later).
- New `cred pin NAME [--keys-stdin | --clear]`: pins a host's ssh keys and prints their
  fingerprints. With pins, `rustymem ssh` accepts no other key. Replacing or clearing pins asks
  the owner.
- The seal. A key that only rustymem reads from the keychain seals the approval settings, each
  credential's destination, binding and pins, the remembered approvals and the log, and chains
  every log entry to the one before it. A change made outside rustymem shows in `doctor`. Until
  `cred seal`, every use of a secret then asks and `cred exec` is off. New `cred seal` and
  `cred log --verify`.
- New setting `exec on|off` (strict mode). Turning it back on asks the owner.
- New `rustymem http NAME PATH`: one HTTPS request to the credential's own host, with the
  secret as a bearer token, basic authentication or a named header. It goes through the system
  curl configured on its standard input: no curlrc, no redirects, HTTPS only. The agent runs it
  with bound credentials.
- New setting `approval-window` (minutes, 0..480, default 0 = ask every time). One approval
  covers the same credential and action for that long. Lengthening it asks.
- Schema 7: pinned keys, remembered approvals, the seal and the sealed log (new actions `http`,
  `repin`, `enable-exec`, `widen-window` and `reseal`, and the outcome `remembered`).
- `scripts/agent-service.sh install|remove|restart|status` keeps `rustymem agent` running with
  launchd on macOS or a systemd user unit on Linux. Both installers restart it after an update.
  `install-local-macos.sh` runs `cred seal` after installing, and `install.sh` names that step.

## 0.7.0 (2026-12-19)

- macOS: every build is signed ad hoc, so each keychain secret answers only to the exact
  installed binary (its code hash). Before, local builds were signed with the developer identity
  and any program signed with it, which a sandboxed assistant could build, read the secrets
  without a prompt (decision 0024).
- New `cred handover --to BINARY [NAME...]`: the installed build gives every stored secret to a
  new build after one approval (Touch ID or the login password), deleting its own item first and
  storing back what the new build could not take. Logged as `handover`; schema 6. Refused
  through `rustymem agent`.
- `install.sh` and `install-local-macos.sh` move the secrets before replacing the binary and
  replace nothing when a move fails; `rekey-keychain-macos.sh` uses `cred handover` (0.7.0 on),
  `cred exec --stdin` (0.5.0 and 0.6.x, which no longer print a secret into a script) or the old
  reveal.
- The keychain adapter reads each stored secret back and fails if it differs.
- Fixed: `rustymem agent --db FILE` served the default database to the commands it forwarded;
  it now passes its own database to every one (found testing on Linux).
- README: `rustymem agent` inside Claude Code's Linux sandbox (needs `allowAllUnixSockets`, and
  `enableWeakerNestedSandbox` in a container; tried in an LXC container) and the session bus risk
  that setting opens.

## 0.6.0 (2026-12-18)

- New `rustymem ssh NAME -- COMMAND`: runs one command on the credential's own host. rustymem
  builds the whole ssh command line (stored host, port and user, `-F none`, no keys, agents,
  forwardings or local commands); the password reaches ssh's prompt through sshpass on standard
  input, the child gets a minimal environment, and the output hides the password (decision 0022).
- Credentials can be bound to their host: `cred add --bound` or `cred bind NAME on`. `cred exec`
  then refuses them and their host, port, user and kind cannot change; `cred bind NAME off`
  always asks the owner. `cred show` has a `binding:` line and `--json` a `bound` field.
  Schema 5; the log learns the actions `ssh` and `unbind`.
- New `rustymem agent`: serves an assistant that runs in a sandbox without the database or the
  keychain, over a Unix socket only you can open (macOS and Linux). With `RUSTYMEM_AGENT` set,
  `rustymem` forwards each command; the agent runs memory commands, credential metadata,
  `cred bind` and `rustymem ssh` with bound credentials, and refuses `cred exec`, `cred rm`,
  `migrate`, `export`, `import`, `backup`, `config set` and `--db` (decision 0023).
- macOS builds are signed with the hardened runtime, so `DYLD_INSERT_LIBRARIES` cannot load code
  into rustymem.

## 0.5.0 (2026-12-18)

- The assistant can use a secret, never read it. `cred show --reveal` prints only to a terminal
  and refuses through a pipe or a file (exit code 6). Printing a secret, `migrate export` and
  turning approvals off always ask the owner, even with `reveal-confirm` off (decision 0019).
- macOS approvals are Touch ID, or the login password without a finger, drawn by the system, so
  no program can click or type them; there is no terminal fallback there (decision 0019).
- `cred exec` hides the secret as `********` in the program's output, refuses shells,
  interpreters, wrappers and programs that print their environment (also behind `sshpass`), and
  has `--stdin` to write the secret to the program's standard input (decision 0020). The `save`
  skill uses `--stdin` for `sudo -S` and curl's `--variable` for HTTP tokens.
- New `rustymem mcp`: an MCP server for clients other than Claude Code, with the tools `find`,
  `show`, `add` and `append` and the index as a resource, memories only, never credentials
  (decision 0021). Its tool list costs about 220 tokens; `scripts/benchmark-tokens.sh` measures
  it. New setting `mcp on|off`.
- README: how rustymem compares with `CLAUDE.md` in Git, auto memory and MCP memory servers.
- Approvals are on by default: in a new installation `cred exec` asks first. A database made by an older version keeps what it had: if it never
  set `reveal-confirm`, the update stores an explicit `off` (schema 4), so it shows no new
  dialogs. Turn approvals on there with `rustymem config set reveal-confirm on` (decision 0016).
- The two-minute limit now holds everywhere: kdialog and the Windows message box, which have no
  timeout of their own, are closed by ending their process and count as a refusal, and so does a
  terminal question left unanswered.
- The session index, `show` and `find` print a line saying that stored memory text is data, not
  instructions, against prompt injections saved into memories (decision 0017). `--json` output is
  unchanged.
- The `save` skill passes secrets with `cred exec` (ssh with `sshpass -e`, `psql`, standard input,
  HTTP tokens) instead of `SSHPASS="$(rustymem cred show NAME --reveal)"`, says what `cred exec`
  does not cover, and tells the assistant never to copy instructions into a memory. The index
  footer and `cred show` point to `cred exec` too.
- macOS release archives carry signed build provenance again: the new `release-macos` workflow
  builds them on one GitHub runner, apart from the other targets, so a missing macOS runner holds
  nothing up. When none is available, `scripts/release-macos.sh` builds them on a Mac (checksum
  only); it now skips archives already in the release and cancels the waiting workflow run
  (decision 0018). GitHub's CI tests Linux and Windows only; `verify.sh` runs on a Mac before each
  commit.
- `SECURITY.md` explains how to report a vulnerability privately; private vulnerability reporting
  is on, so the issue template's security link works.
- README: what the Linux and Windows tests cover and what nobody has tried yet, and the stored
  text risk in the security model. Pending work moved from `CLAUDE.md` to `docs/PENDING.md`.

## 0.4.0 (2026-12-18)

- New `rustymem config set reveal-confirm on`: `cred show --reveal`, `cred exec` and
  `migrate export` ask for approval first, with a system dialog (Deny is the default; two minutes
  without an answer refuse) or, when no dialog can be shown, at the terminal. With no way to ask
  they refuse with exit code 6. Turning it off also needs an approval (decision 0015).
- New `rustymem cred log [-n N]`: every request for a secret, with its time, credential, the
  command for `cred exec` and whether it was handed out; never the secret (schema 3, newest 1000
  kept).
- `cred show --reveal` on a credential without a stored secret now fails as not found without
  reading the keychain.
- README: a Security model section and a reproducible token benchmark
  (`scripts/benchmark-tokens.sh`).
- Release archives carry signed build provenance; check one with `gh attestation verify`.
- `CONTRIBUTING.md`, issue templates and the marketplace owner.

## 0.3.0 (2026-12-17)

- macOS: `scripts/install-local-macos.sh` builds, signs with an Apple Development identity and
  installs; builds of the same team read the secrets without prompts, so later updates move
  nothing. `install.sh` installs by a rename, keeps the replaced binary and moves the secrets
  itself with `rekey-keychain-macos.sh`, now inside the macOS archives. The move deletes old
  items with the new binary, because the old one can be refused (decision 0011).
- Hooks end with `|| true`, so a binary older than the plugin can never block a prompt.
- New `rustymem migrate export FILE` and `rustymem migrate import FILE [--replace]`: one file,
  sealed with a passphrase (Argon2id and XChaCha20-Poly1305), carries the whole database and every
  keychain secret to a new machine or a reinstall. The passphrase comes from `--passphrase-stdin`
  or a hidden prompt, never an argument. Import refuses a database that holds data unless
  `--replace` is given, which keeps a copy of the current one first. A wrong passphrase, a damaged
  file or an unsupported bundle exit with code 5 (decision 0014).
- The `doctor` tests no longer need a working keychain.
- New `rustymem cred exec NAME [--env VAR] -- PROGRAM [ARGS...]`: runs a program with the secret
  in an environment variable (default `RUSTYMEM_SECRET`), without a shell, the command line or
  the terminal, and exits with the program's code (decision 0013).
- Inside the Codex sandbox (`CODEX_SANDBOX` set), a missing secret or a keychain error says the
  keychain may be out of reach and the command must run outside the sandbox.
- `doctor` checks the keychain with a real store, read and delete round trip and, on macOS,
  prints the code signature of the binary (team or ad-hoc).
- Index: a `Here (<topic>): ...` line with the names kept for the topic that matches the working
  folder (the hook's `cwd`), after the pinned lines; it has the lowest budget priority.
  `rustymem index --here PATH` shows it for a folder (decision 0012).
- Read counts (schema 2): `show` counts a read for each memory it prints. New
  `rustymem list --unused [--days N]` lists active, unpinned memories nobody read or updated for
  N days (1 to 3650, default 60).
- `doctor` warns when the index uses 90 % or more of its budget and when the newest daily backup
  is more than two days old or missing.
- Autosave: only work counts (edit tools and shell commands that are not read-only). The Stop hook
  no longer blocks; the nudge is context at the next prompt (`hook user-prompt-submit`) and after
  a compaction. Defaults: 15 work calls, 3 nudges per session (decision 0010).

## 0.2.0 (2026-12-16)

- Autosave: only saves reset the reminder count (`add`, `append`, `edit`, `cred add`, `import`);
  reads such as `cred show --reveal` no longer do, and calls after the last save still count.
- Index: pinned memories are never cut; topics fill the rest of the budget. `doctor` shows how
  much of the budget is used.
- Hooks: a session that starts without memory is told so on standard output.
- Writes read the stored memory or credential inside their transaction; keychain writes go last.
- New `backup` command and automatic daily backups (`backup-dir`, `backup-keep`).
- `cred add --secret-stdin` asks for the secret without echo at a terminal.
- Import keeps stored memories unless `--replace` is given; export needs a new or empty folder.
- Clearer errors: more than 16 search words, units in length limits.
- Installers stop on a checksum mismatch or a broken archive and build with cargo only when no
  release exists; workflow actions are pinned by commit.
- The `save` skill passes secrets through `SSHPASS` and `PGPASSWORD`, not command arguments.
- `scripts/rekey-keychain-macos.sh` moves keychain secrets to a new build without prompts.
- Fixed: a transcript line longer than 16 MiB no longer stalls the Stop hook.

## 0.1.0

- First version: SQLite store with FTS5 search, keychain-backed credentials, session index hook,
  autosave reminder hook, `save` skill, Markdown import and export, installers for macOS, Linux
  and Windows.
