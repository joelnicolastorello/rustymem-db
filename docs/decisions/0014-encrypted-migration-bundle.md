# 0014 One encrypted bundle to move rustymem

Reinstalling or moving to a new machine meant copying the SQLite file by hand and then typing
every secret again, because the daily backups hold no secrets and the keychain cannot be copied.
`rustymem migrate export FILE` writes one file with the whole database and every keychain
secret; `rustymem migrate import FILE [--replace]` puts it back. On macOS it also replaces the
re-key script after a new build: export with the old binary, import with the new one (decision
0009), so the secrets are stored by the binary that will read them.

**Format.** The file is `RUSTYMEM-BUNDLE\0`, a format byte (1), the Argon2id cost (memory in KiB,
passes, lanes, three little-endian u32), a 16-byte salt, a 24-byte nonce and the sealed body. The
key is Argon2id (64 MiB, 3 passes, 1 lane, version 0x13) over the passphrase; the body is sealed
with XChaCha20-Poly1305 and the whole header is authenticated as associated data, so a changed
header or body fails. When reading, the cost in the header must stay inside fixed bounds (at most
1 GiB, 16 passes, 16 lanes), so a crafted file cannot ask for an absurd derivation. A wrong
passphrase and a damaged file give the same error on purpose (exit code 5).
Plaintext: a little-endian u32 with the length of a JSON header, the JSON
`{"format":1,"secrets":[{"name":...,"secret":...}]}` (at most 16 MiB), then the bytes of a
consistent database copy, which must start with `SQLite format 3\0`. Names and secrets go through
the domain constructors. Files over 2 GiB are refused. The file is created new (never over an
existing one), with mode 0600, and removed again if writing fails.

**Passphrase.** 12 to 1024 characters, from `--passphrase-stdin` (all of standard input, one
trailing line break dropped) or typed without echo (twice when exporting); never an argument.

**Restore.** The image is written to a private temporary folder and opened read-only; it must
pass `PRAGMA integrity_check` and carry a schema this build supports (not newer). It is then copied
over the open database with SQLite's backup API and the migrations run, so an older image is
upgraded. Without `--replace`, a database that holds any memory or credential is refused (exit
code 4); with it, the current database is first copied to
`memory-before-import-<unix seconds>.db` next to it. The bundle is opened before anything changes,
so a wrong passphrase touches nothing.

**Limits.** Losing the passphrase loses the file: there is no recovery. While moving, the secrets
and the passphrase live in memory (plaintext buffers are wiped when dropped, but the system may
have swapped them out). The bundle holds every secret, so keep it as private as the keychain.
The restore uses a second connection to the database file, so an in-memory database cannot be
replaced. Key derivation takes about a second and 64 MiB of memory.
