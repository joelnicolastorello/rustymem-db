# Pending work

What is known to be missing or untested. `CHANGELOG.md` has what is done; `docs/decisions` has
why things are the way they are.

## Not tried yet

- A real Linux or Windows machine. The CI tests cover the code on both systems, with stand-in
  programs for the dialogs, but nobody has used the real keychains (Secret Service, Windows
  Credential Manager), the real dialogs (zenity, kdialog, the Windows message box, including the
  two-minute kill), `scripts/install.sh` on Linux or `scripts/install.ps1`.
- A keychain round trip in CI.
- The Windows tests of the dialog adapters and of the two-minute kill: they run on CI for the
  first time with the push of 0.5.0 (the `ci` workflow was off from 2026-12-17 to 2026-12-18).

## To do

- Linux sandbox: check that denying the session bus socket keeps a sandboxed program away from
  the Secret Service while `allowAllUnixSockets` is on, and try the agent on a Linux desktop
  (tried only in an LXC container, 2026-12-19). One of five `rustymem ssh` runs through the macOS
  agent was refused by the server once and never again.
- `cred handover` stores back a secret the new build could not take; if that store fails too,
  the secret is gone (never seen; the error names it).
- Windows: Windows Hello for approvals (`UserConsentVerifier`) and secrets encrypted with a
  Hello-protected key (`KeyCredentialManager`), no administrator needed; a named pipe for the agent.
- Linux: polkit for approvals when its policy file is installed.
- More connectors like `rustymem ssh`, where rustymem builds the command and the secret stays
  bound to its destination: `rustymem http` (a token sent only to its own URL), `rustymem psql`,
  file copies over ssh (`rustymem ssh` passes no standard input today).
- A one-step install, a Homebrew tap and `cargo binstall`.
- A GIF of a session.
- A broker for secrets outside the assistant's sandbox, so an assistant run in a sandbox without
  keychain access can still use them (also what the Codex sandbox needs).
- Log the requests refused before anyone is asked (a pipe, a refused program); the log's schema
  allows only the four current outcomes.
- MCP with more clients: Claude Code on Debian 13 used it (2026-12-18); Codex, Cursor and Claude
  Desktop not yet.
- On Linux without a Secret Service, `doctor` prints the keyring library's message ("No default
  store has been set") instead of saying plainly that there is no keychain.
- Labels for GitHub issues.
- Move `actions/checkout` to a release built for Node 24: the pinned v4.4.0 targets Node 20,
  which GitHub runners now force onto Node 24 with a warning.
- Measure the autosave threshold (15 work calls) with real use.

## Known limits

- `rustymem agent` gives a sandboxed assistant no more than the sandbox keeps from it: Claude
  Code's macOS sandbox allows the keychain service, and Claude's Read and Edit tools run outside
  the sandbox (decision 0023).
- A credential's binding, pins and the approval settings live in the database. The seal notices
  an edit, but a program running as the user can delete the seal key and the sealed rows
  together; the database then looks never sealed and only `doctor` says so (decision 0025).
- Without pins, `rustymem ssh` trusts a host key the first time it sees the host
  (`accept-new`). The askpass channel needs OpenSSH 8.4 or later (`SSH_ASKPASS_REQUIRE`).
- `cred handover` exits 0 when it leaves secrets behind; the install scripts read its report
  (0.8.1). Why macOS refused the installed 0.7.0 build the deletion of its own items is not
  known; the items had been created by the build in `target/release`, before it was copied.
- Each local reinstall costs two approvals on macOS: one for `cred handover`, one for
  `cred seal`.
- The hardened runtime that keeps `DYLD_INSERT_LIBRARIES` out of rustymem applies to macOS builds
  signed from 0.6.0 on; Touch ID works under it (tried on 2026-12-18).
- `cred exec` hides the secret only as it is: a program told to print it reversed or encoded
  leaks it, and so can an allowed program with a shell escape (psql's `\!`, an ssh
  `ProxyCommand`). The refused-program list is a speed bump, not a sandbox (decision 0020).
- On macOS any program of the user can delete rustymem's keychain items without a prompt; it
  cannot read them (decision 0024). `RUSTYMEM_SIGN_IDENTITY` brings back the older, weaker
  binding to a signing identity.
- On Linux, `rustymem doctor` without a Secret Service says "No default store has been set"
  (the keyring library's wording).
- Touch ID approvals need a window session: over SSH into the Mac every approval is refused.
- Linux and Windows approvals are a dialog or the terminal, which a program can answer.

- The autosave rule reads shell commands word by word, so text that only looks like a save (for
  example a heredoc line that starts with `rustymem add`) also counts. It is a reminder
  heuristic.
- The line that marks stored text as data is a hint to the assistant, not isolation
  (decision 0017).
- macOS archives built with `scripts/release-macos.sh` carry no build provenance (decision 0018).
