---
name: secrets
description: Use a password, token or key stored in rustymem-db without ever seeing it - ssh, HTTPS, psql, sudo or another program. Use before running any command that needs a credential rustymem holds.
---

# rustymem-db: using a secret

Look the credential up first (`rustymem find <host or service>`, `rustymem cred show <name>`:
host, port, user, kind and binding, never the secret).

Use `rustymem cred exec <name> --env VAR -- <program> [args]`. It runs the program without a
shell, with the secret only in `VAR`, and hides the secret as `********` in the program's output,
so you use it without ever seeing it. It refuses shells, interpreters, wrappers (`sudo`, `xargs`,
`timeout`) and programs that print their environment; name the program that uses the secret:

- SSH, first choice: `rustymem ssh <name> -- 'command'`. rustymem logs in to the credential's own
  host, port and user and builds the ssh command itself; nothing to choose but the remote command.
  Standard input reaches the remote command (0.8.0 on). A credential bound to its host
  (`binding: bound` in `cred show`) works only this way: `cred exec` refuses it, and never ask to
  unbind it. If ssh says the host key changed, stop and tell the user; never clear the pins.
- SSH for what `rustymem ssh` cannot do (scp, rsync), with an open credential:
  `rustymem cred exec <name> --env SSHPASS -- sshpass -e ssh user@host 'command'`; the same
  with `sshpass -e scp ...` or `rsync -e 'sshpass -e ssh' ...`.
- PostgreSQL: `rustymem cred exec <name> --env PGPASSWORD -- psql -h host -U user db`.
- A program that reads the secret from standard input: `--stdin` writes it there, followed by a
  newline: `rustymem cred exec <name> --stdin -- sudo -S -p "" command`. Remote sudo with the
  same password as the SSH login: put the SSH password in `SSHPASS` with one `cred exec` and
  nest a second with `--stdin` for `sudo -S` on the other side.
- HTTPS with a token, first choice (0.8.0 on): `rustymem http <name> /path [--method POST]
  [--header 'Accept: application/json'] [--auth bearer|basic|header=X-Api-Key] [--data-stdin]`.
  rustymem calls only the credential's own host over HTTPS and puts the secret in the request.
- An HTTP token with `cred exec`, when `rustymem http` cannot do it (curl 8.3 or later):
  `rustymem cred exec <name> --env TOKEN -- curl -sS --variable %TOKEN --expand-header 'Authorization: Bearer {{TOKEN}}' https://host/path`.
- Two secrets: nest one `cred exec` inside another.

`cred exec` does not cover:

- A program that takes the secret only as a command-line argument: other processes can read
  arguments. Prefer its standard input, an environment variable or a file it reads; if there is
  none, tell the user instead of putting the secret on the command line.
- A prompt read straight from the terminal (plain `ssh`, `sudo` without `-S`): use `sshpass -e`
  or `sudo -S` as above. There is no `sshpass` on Windows.
- The Codex sandbox, which cannot reach the keychain: run the command outside it.
- The strict mode (`exec` set to `off`): `cred exec` is refused; use `rustymem ssh` or
  `rustymem http`, and never ask to turn it back on.

With `reveal-confirm` on, each `cred exec`, `rustymem ssh` and `rustymem http` asks the user first
(Touch ID on macOS) and names the command; with `approval-window` above 0, one approval covers
the same credential for that many minutes. If `doctor` reports a broken seal, tell the user and
never run `cred seal` yourself. Never try to read a secret: `rustymem cred show <name> --reveal` prints only to a
terminal for the user, and refuses when you run it. If a task really needs the secret itself, ask
the user to do that step.
