# 0022 `rustymem ssh` and credentials bound to their host

`cred exec` hands a secret to a program the caller chooses. It refuses shells and printers and
masks the output, but an allowed program can still leak the secret in a changed form (an ssh
`ProxyCommand`, a `Match exec` in a config file, psql's `\!`), and nothing stops a tricked
assistant from pointing the program at another host. The only way to close that is that the
caller does not choose the program, its options or the destination.

- `rustymem ssh NAME -- COMMAND` builds the whole command line: sshpass from a system folder
  (`/usr/bin`, `/usr/local/bin`, `/opt/homebrew/bin`, never `PATH`) running `/usr/bin/ssh -F none`
  with fixed options (no keys, agents, forwardings, control sockets or local commands; host keys
  learned on first contact), the stored port and user, `--`, the stored host and then the remote
  command. With `-F none` no configuration file is read, so `ProxyCommand`, `LocalCommand` and
  `Match exec` cannot run anything here; words of the remote command come after the host, so ssh
  takes them as the command, never as options.
- The password goes to sshpass on standard input (sshpass without options reads it there), never
  in a variable or on the command line. The child gets an empty environment plus `PATH` (system
  folders), `HOME`, `USER`, `LOGNAME` and `LANG`, so `DYLD_*`, `LD_*` and `SSH_ASKPASS` set by the
  caller do not reach it. Output goes through the same mask as `cred exec`. Standard input is not
  passed on: sshpass reads the password from it.
- It goes through `SecretGate` like `cred exec` (new log action `ssh`; asks when `reveal-confirm`
  is on) and works with bound and open credentials. For an open credential the host can still be
  changed with `cred add`, so the password goes where the credential points.
- A credential can be bound (`cred add --bound`, `cred bind NAME on`, column `bound`, schema 5):
  then `cred exec` refuses it (`Refusal::Bound`, exit code 6), and `cred add` refuses a new host,
  port, user or kind for it. Binding needs a host and asks nobody, since it only narrows use.
  `cred bind NAME off` always asks the owner (new action `unbind`), like the other actions that
  widen access (decision 0019).
- On macOS the binary is signed with the hardened runtime (`codesign --options runtime`) by
  `install-local-macos.sh`, `release-macos.yml` and `release-macos.sh`: without it, a caller could
  set `DYLD_INSERT_LIBRARIES` and run its own code inside rustymem, which the keychain trusts.

Limits, also in `docs/PENDING.md`: the binding lives in the database, so a program that edits the
database file lifts it (the same limit as `reveal-confirm`); sshpass in a folder the user can write
can be replaced by a program running as the user; Windows has no sshpass, so `rustymem ssh` fails
there with a clear error.
