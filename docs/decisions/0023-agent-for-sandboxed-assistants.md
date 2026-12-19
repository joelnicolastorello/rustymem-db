# 0023 `rustymem agent` for assistants run in a sandbox

Same-user programs cannot be kept apart on Linux and Windows (any program of the user reads the
Secret Service or the Credential Manager), and a root broker is a hard sell for a small tool. The
step that needs no root: put the assistant in its sandbox (Claude Code's `sandbox`, Seatbelt on
macOS, bubblewrap on Linux) without the database, and let a `rustymem agent` of the same user,
outside the sandbox, serve it over a Unix socket.

- `rustymem agent [--socket PATH]` listens on `agent.sock` next to the default database (mode
  0600). A `rustymem` started with `RUSTYMEM_AGENT=PATH` sends its arguments (and standard input,
  only for hooks, `--body -` and `cred add --secret-stdin`, at most 1 MiB) as one JSON line and
  prints the output lines and exit code that come back. The agent runs each allowed command as a
  child of its own binary with `RUSTYMEM_CALLER=agent`, so every rule of a direct run still
  holds (the gate, approvals, masking, terminal-only reveal: the child has no terminal).
- The allow list is in the domain (`agent_policy.rs`): memory commands, credential metadata,
  `cred add`, `cred bind`, `config get`, `doctor`, hooks and `rustymem ssh`. Refused, with exit
  code 6: `cred exec` (it would start a program outside the sandbox), `cred rm`, `migrate`,
  `export`, `import`, `backup`, `config set`, `mcp`, `agent` and `--db` (words after `--` belong
  to the remote command and are not looked at).
- Through the agent `rustymem ssh` takes only bound credentials (`Refusal::Unbound`): an open
  credential's host can be changed with `cred add`, so a sandboxed assistant could point it at
  another host.
- Unix only (the standard library has no Unix sockets on Windows); Windows keeps running every
  command directly.

What it does not cover, also in `docs/PENDING.md`: the sandbox decides what the assistant can
reach. Claude Code's macOS sandbox allows the keychain service (`com.apple.SecurityServer`), so
a sandboxed program can still ask the keychain; rustymem's items answer only to binaries signed
like rustymem, but a program that signs its own build with the same developer identity gets them.
Claude's Read and Edit tools run outside the sandbox and need `permissions.deny` rules for the
database folder. Any program of the user can connect to the socket; that gives it no more than
running `rustymem` directly.
