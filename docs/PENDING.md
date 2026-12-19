# Pending work

What is known to be missing or untested. `CHANGELOG.md` has what is done; `docs/decisions` has
why things are the way they are.

## Not tried yet

- A real Linux or Windows machine. The CI tests cover the code on both systems, with stand-in
  programs for the dialogs, but nobody has used the real keychains (Secret Service, Windows
  Credential Manager), the real dialogs (zenity, kdialog, the Windows message box, including the
  two-minute kill), `scripts/install.sh` on Linux or `scripts/install.ps1`.
- A keychain round trip in CI.
- The `release-macos` workflow: it runs for the first time with the `v0.5.0` tag, if GitHub has a
  macOS runner free (decision 0018).
- The Windows tests of the dialog adapters and of the two-minute kill: they run on CI for the
  first time with the push of 0.5.0 (the `ci` workflow was off from 2026-12-17 to 2026-12-18).

## To do

- A one-step install, a Homebrew tap and `cargo binstall`.
- A GIF of a session.
- A broker for secrets outside the assistant's sandbox, so an assistant run in a sandbox without
  keychain access can still use them (also what the Codex sandbox needs).
- Keep the approval setting where the assistant cannot edit it (the keychain), and make the
  secret log tamper-evident.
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

- `cred exec` hides the secret only as it is: a program told to print it reversed or encoded
  leaks it, and so can an allowed program with a shell escape (psql's `\!`, an ssh
  `ProxyCommand`). The refused-program list is a speed bump, not a sandbox (decision 0020).
- A program running as the user can sign its own binary with the same developer identity, which
  the macOS keychain trusts like rustymem (decision 0019).
- Touch ID approvals need a window session: over SSH into the Mac every approval is refused.
- Linux and Windows approvals are a dialog or the terminal, which a program can answer.

- The autosave rule reads shell commands word by word, so text that only looks like a save (for
  example a heredoc line that starts with `rustymem add`) also counts. It is a reminder
  heuristic.
- The line that marks stored text as data is a hint to the assistant, not isolation
  (decision 0017).
- macOS archives built with `scripts/release-macos.sh` carry no build provenance (decision 0018).
