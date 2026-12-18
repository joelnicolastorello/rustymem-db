# 0019 The owner approves on macOS, and secrets are printed only to a terminal

An assistant runs commands as the user and reads their output, so anything rustymem prints, an
assistant can read. Until 0.5.0 `cred show --reveal` printed the secret to whoever ran it, and an
approval was a dialog button, which desktop-control tools can click, or a terminal answer, which
a program that owns a pseudo-terminal (`script`, `expect`) can type. Someone else at an unlocked
computer could do the same.

The rule now: an assistant can use a secret, never read it, and nobody but the owner can see one.

- `cred show --reveal` prints only when standard input and output are a terminal. A pipe or a
  file, where an assistant or a script reads, is refused before anyone is asked (exit code 6),
  with a message that points to `cred exec`.
- Printing a secret, `migrate export` and turning approvals off always ask the owner, even with
  `reveal-confirm` off. `cred exec` asks only when `reveal-confirm` is on, because using a secret
  without seeing it is what assistants are for.
- On macOS the owner answers with Touch ID, or the login password when there is no finger
  (LocalAuthentication, through the `robius-authentication` crate, so the project keeps
  `unsafe_code = "forbid"`). The system draws the prompt, so no program can click or type the
  answer, and someone without the owner's finger or password cannot pass it. There is no terminal
  fallback on macOS: without a window session (over SSH) the request is refused. The prompt reads
  "rustymem is trying to ..." followed by what will be handed out and, for `cred exec`, the whole
  command.
- Linux and Windows keep the system dialog, then the terminal: weaker, and documented as such.

What it does not stop: a program running as the user can still build and sign a binary with the
same developer identity, which the keychain trusts like rustymem (decision 0011), or edit the
database. Against an assistant that sets out to do that, run it in a sandbox without keychain
access; that needs a broker outside the sandbox and is in `docs/PENDING.md`.
