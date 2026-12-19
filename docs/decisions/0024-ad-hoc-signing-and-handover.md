# 0024 Ad-hoc signing and `cred handover` on macOS

Supersedes the team signing of decision 0011.

A keychain item made by a team-signed binary trusts the requirement "identifier rustymem, signed
by this Apple Development certificate" (seen with `security dump-keychain -a`). Any program the
user builds and signs with that identity meets it, and `codesign` uses the identity without a
prompt; Claude Code's macOS sandbox lets commands reach the keychain service. So a sandboxed
assistant could build a reader and get every secret. An ad-hoc signed binary is trusted by its
code hash (`requirement: cdhash H"..."`, partition `cdhash:...`), which no other code can have.

Tried on 2026-12-19 with throwaway secrets: a copy of the ad-hoc build at another path reads its
items without a prompt; the same code signed with the developer identity waits on a keychain
prompt; a new build cannot delete an item of another build ("Invalid attempt to change the owner
of this item"), and the old build cannot either once it runs from a copy instead of the place it
was installed. Reading and deleting differ: any program may delete an item without a prompt.

So:

- `install-local-macos.sh` signs ad hoc with the hardened runtime, like the releases
  (`RUSTYMEM_SIGN_IDENTITY` keeps the old way for whoever wants it).
- `cred handover --to BINARY [NAME...]` runs in the installed build, still in its place: after
  one approval it reads each secret, deletes its own item, and runs `BINARY --db <throwaway>
  cred add NAME --secret-stdin`, which creates a new item owned by the new build. If that fails
  it stores the secret back. The keychain adapter reads every stored secret back.
- Both install scripts move the secrets before the rename and replace nothing if a move fails.
  `rekey-keychain-macos.sh` uses `cred handover` from 0.7.0 on; for 0.5.0 and 0.6.x, which print
  a secret only to a terminal, it uses `cred exec --stdin` against a copy of the database: the
  old build hands the secret to the new one under a temporary name, deletes its item, and the
  new build stores it under the real name. Bound credentials are refused there and listed.

The owner's 81 secrets moved this way from 0.6.0 to 0.7.0 with no prompt.
