# 0026 Fixes from the review of 0.8.2: secrets, the seal, approvals and concurrent writes

A review of 0.8.2 (commit fda727f, 2026-12-20) listed twenty findings, twelve about security or
lost data. This records what changed and the one fix left for later.

## The keychain is shared; rustymem now touches only what it owns

Every installation uses the keychain service `rustymem-db`, with the credential name as the
account. Two databases on one user (a test database, `handover.db`, `spare.db`) therefore see
the same secrets. A full fix gives each database a namespace of its own; that is **not done**
(see below). Until then:

- `cred rm` deletes a secret only when its row says one is stored (`has_secret`), so removing
  metadata in a second database no longer deletes the first one's secret.
- `doctor` makes its keychain round trip in a service of its own (`rustymem-db-doctor`) under a
  name unique to the run, and refuses to touch an entry that already exists there. Before, it
  wrote and deleted `rustymem-doctor-probe` in the shared service, which is a valid credential
  name.
- `cred handover` keeps a copy of each secret in `rustymem-db-handover` until the new build
  holds it, and puts it back when the new build failed and the old entry is gone. A handover
  that leaves anything behind exits 7 (new) with the names; the rekey script accepts 0 or 7
  and then moves the rest as before. A full handover with nothing to move still asks the owner,
  and the seal is released only when there was one.

### Why the namespace waits

`cred handover` and `scripts/rekey-keychain-macos.sh` move secrets between builds through
scratch databases that share accounts with the real one. A receiver that wrote into a new
namespace while the sender (0.8.x) still read the old one could leave the owner's secrets
somewhere neither build looks, and the only real test is the macOS keychain itself, which the
test suite never touches. The plan, in `docs/PENDING.md`: a row in the database with its
namespace, the sender passing the namespace explicitly to the receiver, and a bridge that reads
the old service for one release.

## Keychain and database undo each other

A secret is written last in the transaction. If the commit then fails, `cred add` puts back
the value the keychain held (or deletes the new one) and `cred rm` stores the deleted secret
again. A failed `COMMIT` that leaves the transaction open is rolled back before the connection
is used again. `migrate import` stores the bundle's secrets with a journal of what the keychain
held and gives it back when the restore fails; the restore itself migrates and checks a staged
copy first (same tables, views and triggers as a new database, foreign keys, FTS integrity),
so a sound SQLite file of another application is refused before anything is replaced. A
database with described topics or changed settings counts as holding data. `migrate export`
fails when a stored secret is missing from the keychain, and when the set of stored secrets
changes while the snapshot is taken.

## Schema 8: remembered approvals follow their credential

Triggers delete the remembered approvals of a credential when it is deleted or changed, and all
of them when `approval-window` changes. The gate writes the log row before it remembers an
approval, so an approval whose log entry failed is never remembered. A restored image brings no
remembered approvals and no seal.

Migrations now run in one transaction taken before the version is read again. A creation cut
short starts over as a new database instead of looking like a 0.4 database (which kept
`reveal-confirm off`, decision 0016), and a database from a newer version is refused untouched.

## The seal is written with the change

`SealKeeper` wraps the credential, settings and restore ports. Each write reseals in the same
transaction when the seal was intact and leaves a broken seal broken; a seal that cannot be
written undoes the change and the command fails. The binary no longer reseals after the
command, and presentation no longer decides when the handover releases the seal.

## The agent manages credentials only with the owner

The new action `manage` (always asks) covers an assistant, through `rustymem agent`, that
changes the host, port, user or kind of a credential with a stored secret, gives it a new
secret, or binds it. A note or a topic needs nobody. The owner's own `cred add` and `cred bind
NAME on` are unchanged. The agent client reads `--secret-stdin` without echo at a terminal, and
what a forwarded command reads from standard input is decided from the parsed command
(`-b -`, `append NAME -`), not from its words. `-` with nothing on standard input is an error,
so an empty pipe never empties a body. The agent removes only a socket nobody answers on: a
regular file or a link at the socket path is refused.

## Decide outside, check inside

`cred bind`, `cred pin` and `config set` may ask the owner or the network, so they decide
outside the transaction and then re-read inside it; if the credential or the settings changed
meanwhile they fail with a conflict instead of writing an old copy back. Handing out a secret
re-reads the credential after the approval and refuses when it changed. Hook bookkeeping saves
only if the session row is still the one it read (a late hook reads again, up to three times),
and a memory save resets the autosave count only when its tool result came back without an
error.

## The log keeps less than the dialog shows

The approval dialog shows the command, up to 200 characters and marked when cut (decision 0027
adds argument boundaries, the cut notice in the macOS prompt and the reuse window). The log keeps, for `cred exec`, the program and
the number of other words; for `rustymem ssh`, the destination and the number of words; for
`rustymem http`, the method and the URL without user, query or fragment.

Values of one to three bytes are still not masked in `cred exec` output (decision 0020); the
README now says so.

## Smaller fixes

- Backups are written in a private folder and published with a hard link, which fails when the
  name is taken, so two copies never share a name.
- `list` takes one filter at a time; `--unused` follows decision 0012 (the last read decides),
  and the help says so.
- An HTTP body over 16 MiB and standard input over 1 MiB are refused instead of cut.
- `rustymem mcp` searches memories only, so credentials never decide its fallback to any word.
  The CLI limit applies to memories and credentials apart.
- Types that may carry a secret as plain text (`SaveCredentialInput`, the agent's request) no
  longer derive `Debug`; a secret read back from the keychain is no longer trimmed.
- Confirmation texts of writes moved to the message catalog.
- Tests use a stand-in keychain in a folder (`RUSTYMEM_TEST_VAULT`, debug builds only), so no
  test reaches the real keychain.

## Measured, not changed

Search sorts by BM25 through a temporary structure; with 10,000 matching memories it took
about 3 ms. Prefix indexes or another ranking wait for a measurement on real data
(`docs/PENDING.md`).
