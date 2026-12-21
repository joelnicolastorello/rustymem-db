# 0029 Versioned keychain entries per database

Closes what decisions 0026, 0027 and 0028 left open about the keychain, and the findings 3, 4,
5, 6 and 16 of the fourth review (`recomendaciones-4.md`): two databases of one user shared
secrets of the same name; a cut between the keychain write and the SQLite commit left them
apart; a failed commit's put-back could overwrite a later rotation; a change of the secret alone
in the same second looked unchanged to an approval in flight; a partial macOS handover could get
stuck; and the rekey script needed temporary names. Schema 9.

## Design

- **A namespace per database.** Migration 0009 creates the table `installation` with a random
  namespace of 32 lowercase hex digits (`lower(hex(randomblob(16)))`), the path that claimed it
  and the next version number. The keychain service of a database is
  `rustymem-db.<namespace>`; rustymem 0.8 and older used the one service `rustymem-db` for all.
- **One entry per version.** A secret lives in the account `<name>#<version>` (names are slugs,
  so `#` cannot be part of one). Versions are never reused within a namespace. The current
  version of each credential is the row of `secret_versions` (credential, version, holder); a
  credential marked as stored without a row still reads the shared service of 0.8.
- **The current version is committed with the change.** A change writes its new entry first and
  records it in `secret_journal` as `pending`, in a transaction of its own. The change's own
  transaction then adopts it (the pending row goes, the previous version becomes `retired`, the
  version row points at the new one) or retires the current one (`cred rm`, `migrate import`).
  After the commit, `settle` deletes retired entries; a failed change deletes only its own new
  entry (`discard`). The application layer drives this through the port `CredentialSecrets`
  (`stage`, `reserve`, `adopt`, `retire`, `discard`, `settle`, `summary`, `claim_here`); the
  adapter is `infrastructure/src/versioned_vault.rs` over `sqlite/secret_versions.rs`.
- **Cuts are finished at the next start.** Every run settles before its command: retired entries
  are deleted, and a pending one older than 15 minutes is taken for a cut and retired, so a late
  adoption of it conflicts instead of pointing at a deleted entry. A locked keychain only leaves
  the work for the next run (`doctor` counts it).
- **Adoption checks what it replaces.** A staged version carries the slot it was read from;
  `cred handover` and the move from the shared service adopt only if that slot is still current,
  so a rotation meanwhile is kept, never undone. A plain change never retires a shared entry,
  which may belong to another database; only the move from the shared service does, by name.
- **Approvals compare versions.** `RevealSecret` reads the slot before asking and compares it
  again under the write lock, so a new secret in the same second is a conflict.
- **A copy of the file is read-only for the keychain.** The first open claims the namespace for
  the database's full path. A file opened elsewhere (a daily backup, a copy, a moved file) reads
  secrets but every keychain write is refused (`AppError::ForeignCopy`, exit 1) and it never
  settles, so it cannot delete entries the original still uses. `cred claim` records the new path
  after a move; claiming a copy that lives beside its original would let both delete each
  other's old versions, so the help says to copy with `migrate export` and `migrate import`.
- **Restores keep the namespace.** `migrate import` never copies `installation`,
  `secret_versions` or `secret_journal`; it retires the local secrets and adopts the bundle's
  inside its one transaction.

## Moving the secrets of 0.8

- **The migration touches no entry.** Schema 9 only adds tables; a database of 0.8 keeps reading
  each secret from the shared service until it moves.
- **`cred handover --in-place`** moves them, one name at a time and resumable: the shared entry
  is read, a new version is written and adopted (only if the slot is still the shared one), and
  the shared entry goes only after that commit. Anything left exits 7 with one `pending NAME`
  line per secret; the next run skips what already moved. `doctor` counts what is left. It asks
  nobody: the secret stays with the same build and the same database.
- **A handover from 0.8.** Released 0.8 builds delete their own entry, then run the new build as
  `cred add NAME --secret-stdin` on a new throwaway database named `handover.db`. A 0.9 build
  recognizes exactly that (a database file that did not exist, with that name, a bare `cred add`,
  not through the agent) and keeps the bytes in the shared service as `cred receive` would, so
  nothing lands in the throwaway namespace. The installer then runs `cred handover --in-place`
  with the installed build.
- **A handover from 0.9 on** reserves a version in the sender's namespace, the new build writes
  exactly that entry (`cred receive NAME --namespace NS --version V`, never replacing an existing
  one) and the sender adopts it with the new build's id (the SHA-256 of its file) as holder. A
  later run skips what that build already holds and releases the seal only when nothing is left;
  the old entry is cleaned up like any retired version, so macOS refusing the old build the
  deletion no longer blocks anything.
- **The way back.** `cred handover --to OLD --shared` gives every secret back to a 0.8 build in
  the shared service (the 0.8 build stores it with its own `cred add`); a secret that ends with a
  line break is never given, because 0.8 would drop it. Together with the copy of the database
  the installer makes before the first move (`db-before-install-*.db` in the state folder), that
  undoes the upgrade: hand the secrets back, install the 0.8 binary kept as `previous-rustymem`,
  and put the copy back with `cp` while no rustymem runs.

## The installers (finding 6) and the rekey script (finding 16)

`install.sh` and `install-local-macos.sh` keep the exact new build as
`~/.local/state/rustymem-db/receiver-rustymem` and a record (`install.pending`: phase, the hashes
of the installed and the kept build, the install path) before anything moves. A second run goes
on from the recorded phase with that kept build, never with a new download or build, and stops
if it is missing or changed. The installed binary is replaced only after every secret moved, and
the result is checked by hash. Then `cred handover --in-place` and `cred seal` run, and the record
and the kept build are removed.

`rekey-keychain-macos.sh` only reruns the resumable handover for builds from 0.9 on. For 0.7 to
0.8.x it keeps the one-by-one fallback, now on the original database (a copy carries the seal of
another path, so a sealed installation refused every read), with the temporary name in a fresh
throwaway database and the final store through the 0.8 receiving path. Exit 6 says whether the
credential is bound or the approval or seal refused it, and only the first is told to unbind.
Anything left exits 7 with `pending NAME` lines.

## Limits

- **Not tried on the real macOS keychain.** Everything above runs against the folder stand-in
  (`RUSTYMEM_TEST_VAULT`) and an in-memory keychain with injected failures. Untested: the ACLs of
  versioned entries created by one ad-hoc build and adopted by another, the `security` fallback
  for deleting retired versions, the 0.8 → 0.9 handover through the `handover.db` recognition,
  the installers and the rekey script (checked with `sh -n` only), and Touch ID prompts during
  `--in-place`. Try them on a throwaway user account or with a copy of the database and a test
  credential before installing over the owner's 82 secrets.
- **A copy put back over the original.** Its rows may point at versions retired since; those
  secrets then read as missing. Use `migrate export` and `migrate import` to carry secrets.
- **Shared entries are per name.** Moving a secret out of the shared service deletes the shared
  entry of that name, which a second 0.8 database of the same user may still read; this is what
  0.8's own `cred rm` did.
- **Resuming a cut 0.8 → 0.9 handover.** If a 0.8 build's handover stops half way, a second run
  of the same 0.8 build reads the entries the new build already wrote in the shared service, and
  macOS may ask for the login password for each. Run the new build's `cred handover --in-place`
  instead once it is installed.
- **Entries left by a crash before the journal row.** A crash between reserving a version and
  writing its entry leaves a pending row without an entry; settling deletes nothing then and only
  clears the row.
- Linux and Windows have no per-binary ACL; the namespace and versions work the same way there,
  and the installer runs `--in-place` after the install.
