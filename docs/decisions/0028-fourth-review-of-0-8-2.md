# 0028 A fourth review of 0.8.2: private staging, approvals, MCP and imports

A fourth, independent review (2026-12-20, commit `7dd7fcd`) listed 23 findings (6 high, 14
medium, 3 low). Each was checked against the code first; this records what changed, what was
already covered by decisions 0026 and 0027, and what is left. Schema still 8.

## Files are private from the moment they exist

The staging folders of `backup`, the daily backup and the migration snapshot, the restore image,
the askpass folder and the handover's scratch database are created `0700` and their files `0600`
with exclusive creation (`infrastructure/src/private_files.rs`), whatever the umask. `VACUUM
INTO` writes into an empty private file it finds, so SQLite keeps that mode. A Markdown export
creates its new folders `0700` and writes each file through a unique `0600` temporary file in the
same folder. On Windows no mode is set: the temporary folders live in the user's profile, whose
ACL is the user's.

## Approvals

- **The last check and the read share the write lock.** After the owner answers, `RevealSecret`
  compares the credential and reads the keychain inside one write transaction. Every credential
  write changes the keychain inside its own write transaction, so a rotation can no longer land
  between the check and the read. Left: a change of the secret alone, in the same second, keeps
  the row equal (the state and the time are the same); the approved destination then gets the
  current secret, which is what that destination needs. A version per change belongs to the
  versioned keychain entries below.
- **Pinning through the agent always asks**, the first pin included, and every pin question names
  the host, port, where the keys came from and the fingerprints before and after, worked out
  before anyone is asked. The owner's own first pin still asks nobody.
- **Questions say their scope**: an assistant's `cred bind NAME on` names the destination; a
  longer `approval-window` says both values; a remembered approval says it covers any command or
  path of that kind with that credential, in the dialogs and the macOS prompt.

## MCP stops when it is turned off

The server reads the `mcp` setting before each request and ends the session (exit 6) when it is
off or unreadable; `add` and `append` read it again inside their write transaction. `show` takes
at most 20 names a call and loads each distinct name once (also on the command line).

## Imports and restores

- The restored settings keep `mcp` off when either side has it off, and the local backup policy
  as a whole (folder and `backup-keep`).
- A database whose only data is the secret log or a seal is not empty: `migrate import` then
  needs `--replace`, which takes the safety copy. Autosave counters of assistant sessions are not
  history and do not count.
- The staged image's session rows and secret-log rows are read through the repositories' and the
  domain's conversions, and after the copy the credentials marked as stored must be exactly the
  image's.
- A migration bundle larger than the 2 GiB the reader accepts is never written.
- The Markdown reader refuses a file over 1 MiB or not UTF-8, naming it, instead of cutting or
  changing it. Front matter closes only at a whole `---` line, `\r\n` included, and a block with
  no field the reader knows stays part of the body.

## Smaller fixes

- `rustymem http` passes `--globoff`, so `[1-2]` in an approved path is one request, and the
  stored host must be a DNS name or an IP address (IPv6 bracketed in the URL); a URL, user, port,
  path, query or fragment in the host is refused.
- Daily backups: copies dated after today are neither counted nor pruned, so today's copy always
  stays; they do not make the backups look fresh; an empty file is not a backup.
- The agent gives a request 30 seconds in all (not per read), stops waiting after 30 seconds for
  a client that does not read, and stops the command when its client is lost.
- A forwarded `rustymem http --data-stdin` carries its body as bytes up to 16 MiB, as when run
  directly.
- The autosave reader holds back the oldest save still waiting for its result, so the count is
  the same however the transcript is cut into reads, and it always moves past a line too long to
  read.
- Install and rekey scripts (macOS, not run here): the temporary name of the one-by-one move is
  short and of this run only, and a name already in the keychain stops the move before anything
  is written; the list of moved names is kept while some were refused; when the move fails,
  `install.sh` keeps the new build's exact file next to its state and says how to finish.

## Already covered or left for later

- **A keychain namespace per database** (finding 2) and **versioned keychain writes with a
  journal** (finding 4): as in decisions 0026 and 0027, pending (`docs/PENDING.md`); both need
  the real macOS keychain and the rekey script.
- **The handover across two builds** (finding 10): a per-entry journal kept from the first
  handover until the seal is handed over, and resuming from it, needs the real keychain; only the
  script changes above were made.
- **A separate keychain service for the rekey script's temporary entries** (finding 11): the
  0.5 and 0.6 path stores them through the new build's `cred add`, which writes only to the
  shared service; a hidden option for another service would need the same real-keychain test.
- Export does not warn when an existing destination folder is open to others.
