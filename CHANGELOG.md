# Changelog

## 0.9.2 (2026-12-21)

- Added: `find` also matches other forms of a word in memories, in Spanish and English
  (`despliegue` finds `despliega`, `desplegar` and `despliegues`; `deploy` finds `deployed`).
  Matches as typed still come first. A small stemmer of our own and a second full-text index of
  stems, filled by itself on upgrade (decision 0030, schema 10). Credentials are searched as
  before.

## 0.9.1 (2026-12-21)

- Fixed (Windows): `rustymem http` could not resolve any host because the child's environment
  lost `SystemRoot`, so Winsock did not start. The minimal environment of curl, ssh,
  ssh-keyscan and the handover receiver is now built in one place
  (`infrastructure/src/programs/environment.rs`); on Windows it keeps `SystemRoot`,
  `SystemDrive`, `WINDIR`, `TEMP`, `TMP`, `USERPROFILE`, `APPDATA` and `LOCALAPPDATA`, with
  `PATH` set to `System32` under `SystemRoot`.
- Fixed: `doctor` printed the keychain line and the namespace line on one line.
- Fixed: the index header and `doctor` use the singular for a count of one (`1 topic`).

## 0.9.0 (2026-12-20)

Decision 0029 and the rest of the fourth review (`recomendaciones-4.md`). Schema 9.

- Changed (keychain): each database keeps its secrets in its own keychain service,
  `rustymem-db.<namespace>`, one entry per version (`NAME#VERSION`); the current version is
  committed in SQLite with the change, a journal finishes or undoes a cut at the next start, and
  old versions are deleted after the commit. Two databases no longer share secrets of the same
  name, a failed commit never undoes a later rotation, and an approval in flight notices a new
  secret stored in the same second.
- Added: `cred handover --in-place` moves the secrets of rustymem 0.8 out of the shared service,
  resumable, exit 7 with `pending NAME` lines for what is left; `doctor` shows the namespace and
  what is left to move or delete. The upgrade itself touches no keychain entry.
- Changed: `cred handover` is resumable per entry and asks nothing of the old entries; the new
  build writes a version the sender reserved (`cred receive NAME --namespace NS --version V`).
  `cred handover --to OLD --shared` gives the secrets back to a 0.8 build. A handover from a 0.8
  build lands in the shared service, ready for `--in-place`.
- Added: `cred claim`. A copy of a database file (or a moved one) reads secrets but changes none
  until it is claimed (exit 1, `ForeignCopy`).
- Fixed: `migrate import` copies the image into a clean database of this build and checks every
  row through this build's views before and after replacing the rows; an image's own views and
  triggers no longer decide what is accepted. `backup-dir` and `backup-keep` stay local, and a
  setting name with spaces around it is refused (in an image, and by a new trigger).
- Fixed: imported settings can no longer keep `mcp` on or weaken a protection through a name
  that only looks like a setting.
- Fixed: after an approval, the gate checks again that `exec` is on and that approvals did not
  become required meanwhile.
- Fixed: a waiting MCP request reads nothing once MCP is off; MCP refuses text that is not UTF-8
  instead of saving it damaged; the 20-name limit of `show` applies to the CLI and the agent too.
- Fixed: forwarded hooks read only transcripts inside the assistant's folders, without following
  links; the agent creates its folder private, notices a silent client that went away and stops
  the whole process group of its command.
- Fixed: `cred pin` refuses malformed public keys and reports a scanner failure instead of
  dropping it; the HTTP approval names how the credential is sent (`auth=bearer` and so on).
- Fixed: a damaged daily backup (failed `quick_check` or another schema) no longer counts as a
  backup; a new database file is `0600` from creation.
- Fixed: a Markdown export reads in one transaction and publishes a finished folder by rename;
  front matter with default values stays front matter; a save without a result stops holding the
  autosave reminder after eight later calls.
- Changed: the help and the `cred bind` question say a bound credential serves `rustymem ssh`
  and `rustymem http`.
- Scripts (macOS, checked with `sh -n` only): the installers keep the exact receiving build and
  a record of the install phase, resume from it, back up the database before the first move,
  check the installed file by hash and then run `cred handover --in-place` and `cred seal`; the
  rekey script reruns the resumable handover for 0.9 builds, keeps the 0.7–0.8 fallback on the
  original database, needs no temporary names in the shared service, and tells a bound secret
  from a refused one.
Decision 0028, from a fourth review of 0.8.2. Schema still 8.

- Fixed (privacy): backup, snapshot and restore staging, the askpass folder and the handover's
  scratch database are `0700`/`0600` from creation, whatever the umask; a Markdown export is
  private to the user and writes through unique temporary files.
- Fixed: after an approval, the last check of the credential and the keychain read happen under
  the write lock, so a rotation cannot slip in between.
- Fixed: through the agent, `cred pin` always asks, the first pin too; every pin question shows
  host, port, source and the fingerprints before and after.
- Fixed: `config set mcp off` also ends MCP sessions already open, before the next request and
  inside each write; MCP `show` takes at most 20 names.
- Fixed: `migrate import` keeps `mcp` off and the local `backup-keep`; a database whose only data
  is the secret log or a seal needs `--replace`; session and secret-log rows of the image are
  checked; a bundle over 2 GiB is never written.
- Fixed: `rustymem http` turns curl's URL ranges off and refuses a stored host that is not a
  name or an IP address.
- Fixed: approval questions name the destination of an assistant's `cred bind`, both values of
  a longer `approval-window`, and that a remembered approval covers any command of that kind.
- Fixed: Markdown import refuses a file over 1 MiB or not UTF-8 instead of cutting it; front
  matter closes only at a whole `---` line and a block without known fields stays body.
- Fixed: daily backups dated after today never push out today's copy; an empty file is not a
  backup.
- Fixed: the agent's 30 seconds for a request are a total, a client that stops reading is
  dropped and its command stopped, and a forwarded HTTP body travels as bytes up to 16 MiB.
- Fixed: the autosave count no longer depends on how the transcript is cut into reads.
- Changed: `show` with a name twice shows it once.
- Scripts (macOS, untested here): the rekey script's temporary names are short and never
  overwrite an existing item, its progress list survives refusals, and `install.sh` keeps the
  new build when a move fails.

Decision 0027, from a third review of the 0026 fixes. Schema still 8.

- Fixed (isolation): `RUSTYMEM_TEST_VAULT` is refused by release builds and together with
  `RUSTYMEM_AGENT`, so a test or the benchmark run with an inherited agent socket can no longer
  write to the real database; the tests and the benchmark drop every inherited `RUSTYMEM_*`.
- Fixed (data safety): `migrate import` checks the image's columns, rows and both search
  indexes and that its secrets are exactly the bundle's, then replaces the rows in one
  transaction with the keychain writes, instead of swapping the file. With `--replace`, a write
  after the safety copy stops it. The restored settings never weaken `reveal-confirm`, `exec`,
  `approval-window` or `backup-dir`; the result lists what was kept.
- Fixed: `migrate export` fails when the database changes between reading the secrets and the
  snapshot.
- Fixed: an assistant's change decided on a missing credential conflicts when one appears; a
  remembered approval is stored only if the credential is unchanged, for the shorter window.
- Fixed: the approval question shows argument boundaries, a cut command also in the macOS
  prompt, the concrete change of a `manage` request and how long a remembered approval lasts.
- Fixed: a sealed database whose seal key cannot be read is "cannot be checked" (handled like a
  broken seal, credential and settings writes refused) instead of "unavailable".
- Fixed: `cred handover` counts a secret as received only on the new build's `received NAME
  BYTES` line (hidden `cred receive`); a final line break survives the handover and the bundle;
  exit 7 lists `pending NAME` and the rekey script moves exactly those.
- Fixed: the agent relays output as bytes in size-limited chunks, turns a relay failure into exit
  code 1, serves at most 16 connections and waits 30 seconds for a request.
- Changed: daily backups go to `<backup-dir>/db-<id>/`, per database; copies directly in the
  folder are left alone. Dates in names must be real dates.
- Fixed: a database of a newer schema is refused before its file or journal mode is changed;
  `show` counts its reads in one transaction (a name asked twice counts once); `import`
  skips every file of a name used twice in the same import, also in `--dry-run`; `find` breaks
  rank ties by name and skips the any-word retry for one useful word; the autosave reader waits
  for a pending tool result and reports lost save races; the MCP index omits credential-only
  topics and counts; `doctor` measures long memories in SQL; the file-size architecture test
  counts code after test helpers; one transaction closing serves the unit of work and the seal.
- Fixed: the `cred exec` refusal text promised the secret is never shown; it now says the
  program gets it whole and only literal matches are masked.

Decision 0026, from the review of 0.8.2. Schema 8.

- Fixed (data loss): `cred rm` deleted the keychain secret of the same name even when its row
  had none, so removing metadata in a second database deleted the first one's secret. It now
  deletes only a secret its row says is stored.
- Fixed (data loss): `doctor` wrote and deleted `rustymem-doctor-probe` in the credentials'
  keychain service. It now uses a service of its own, a name unique to the run, and refuses an
  entry that already exists.
- Fixed (data loss): `cred handover` keeps a copy of each secret in a service of its own until
  the new build holds it and puts it back if the move fails; it exits 7 naming what it left
  (was 0). `rekey-keychain-macos.sh` accepts 0 or 7. A full handover with nothing to move
  still asks, and releases the seal only when there is one.
- Fixed: `migrate export` wrote a bundle without the secrets missing from the keychain; it now
  fails, and also when credentials change while it runs.
- Fixed: remembered approvals outlived their credential. Schema 8 drops them when the
  credential is deleted or changed or `approval-window` changes; an approval whose log entry
  fails is not remembered, and a restored image brings none.
- Fixed: a database whose creation was cut short came back as an old one with approvals off.
  All migrations run in one transaction under the write lock; a newer schema is refused.
- Fixed: the seal was updated after the command, with its errors ignored. Credential, settings
  and restore writes now seal in the same transaction and fail when the seal cannot be written.
- Fixed: through `rustymem agent` an assistant could change where a stored secret goes (host,
  port, user, kind, a new secret, binding it) without you. That now asks you (`manage`).
- Fixed: `cred add --secret-stdin` through the agent echoed a secret typed at a terminal; the
  client now reads it without echo. Standard input of a forwarded command is decided from the
  parsed command, so `-b -` and `append NAME -` get it; `-` with an empty input is an error
  instead of an empty body or an empty paragraph.
- Fixed: `rustymem agent` removed whatever was at the socket path when nobody answered; it now
  removes only a dead socket and refuses a file or a link.
- Fixed: `migrate import` replaced the database before checking it; the image is now migrated
  and checked on a copy (tables, views, triggers, foreign keys, FTS), secrets are stored with a
  journal and given back if the restore fails, and a database with described topics or changed
  settings is not taken as empty.
- Fixed: when the database commit failed, the keychain kept the new value or lost the deleted
  one; both are now put back, and a failed commit no longer leaves the transaction open.
- Fixed: `cred bind`, `cred pin` and `config set` could write an old copy over a change made
  while they asked you or scanned the host; they now fail with a conflict. Handing out a secret
  checks that the credential did not change while you were asked.
- Fixed: two backups could share one name; a copy is now published with a hard link that fails
  when the name is taken.
- Fixed: a late hook could move the session's transcript position back, and a failed memory
  save reset the autosave count; saves now count only with a successful tool result.
- Fixed: an HTTP body over 16 MiB and standard input over 1 MiB were cut instead of refused.
- Changed: the log of secret uses keeps the program (`cred exec`), the destination (`ssh`) or the
  method and the URL without user, query or fragment (`http`), not every argument; the approval
  dialog still shows the whole command.
- Changed: `list` takes one filter at a time; the `--unused` help follows decision 0012.
- Changed: `rustymem mcp` searches memories only, so credentials never decide which memories it
  returns; the `find` limit applies to memories and credentials apart, as the help now says.
- Changed: a secret read from the keychain is no longer trimmed; types that carry a secret as
  text no longer derive `Debug`; write confirmations come from the message catalog.
- Tests use a stand-in keychain in a temporary folder (`RUSTYMEM_TEST_VAULT`, debug builds only).
- Docs: README (exit code 7, doctor, handover, export and import checks, short secrets are not
  masked, the agent's `manage`), `docs/ARCHITECTURE.md` (which writes are transactions),
  `docs/PENDING.md` (keychain namespace, search measurement).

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
