# 0015 Approval before secrets and a log of every request

The assistant can read any stored secret with `cred show --reveal` or use one with `cred exec`.
That is the point of the tool, but a prompt injection (a web page or a file with hidden
instructions) can make the assistant do it for someone else, and nothing recorded that it
happened.

Every way out for a secret now passes one gate (`SecretGate` in the application layer):
`cred show --reveal`, `cred exec`, `migrate export` (once, when any secret is stored) and turning
the approval setting off.

- `config set reveal-confirm on` (default `off`) makes the gate ask the person at the computer
  before each one. The question names the credential and, for `cred exec`, the whole command
  line, cleaned (printable ASCII, `<`, `>` and `&` replaced, spaces collapsed) and cut at 200
  characters with a warning. Showing only the program name was rejected: `sh -c '...'` or a
  look-alike `psql` in another folder would pass unnoticed.
- The question is a system dialog first (macOS `osascript` with the texts passed as arguments;
  Linux `zenity --no-markup`, then `kdialog`; Windows a PowerShell message box with the texts in
  environment variables), "Deny" is the default button and two minutes without an answer refuse.
  Only when no dialog can be shown does it ask at the terminal, and only if standard input and
  standard error are both a terminal. The terminal comes second because a program that owns a
  pseudo-terminal (`script`, `expect`) can type the answer there.
- With no dialog and no terminal the request is refused (exit code 6). The binary reads
  `RUSTYMEM_APPROVAL=none` to refuse without asking; it can only make the gate stricter, and the
  tests use it.
- Turning the setting off needs an approval; turning it on does not.
- A credential without a stored secret fails as not found before anyone is asked.

Every request is logged, approvals on or off, in the `secret_uses` table (schema 3): time,
action, credential, command and outcome (`given`, `approved`, `denied`, `no-prompt`). Never the
secret. The newest 1000 rows stay. A log that cannot be written stops the request, so nothing is
handed out unrecorded. `rustymem cred log [-n N]` shows it.

Limits, written in the README's security model: this guards against an assistant that is
tricked, not against a program that already runs as the user. Such a program can edit the
database (turn the setting off, delete log rows), point `--db` at a database of its own, read the
Linux Secret Service directly while it is unlocked, or click the dialog with desktop-control
tools. The macOS keychain still asks for the login password when another program reads a
rustymem item.

Changed in 0.5.0: approvals are on by default for new databases (decision 0016), and the two
minutes hold on every system. A dialog program still open then is killed and counts as a refusal
(kdialog and the Windows message box have no timeout of their own; osascript and zenity also close
by themselves), and the terminal question refuses after two minutes too.
