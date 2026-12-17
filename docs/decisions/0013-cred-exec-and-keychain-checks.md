# 0013 `cred exec` and real keychain checks

Using a secret meant `SSHPASS="$(rustymem cred show NAME --reveal)" cmd`, which puts the secret
through a shell and, in many setups, into a terminal or a log. Two more problems came up: inside
the Codex sandbox the keychain cannot be reached, so `--reveal` said "not found", and `doctor`
only asked whether a keychain exists, not whether it works.

`rustymem cred exec NAME [--env VAR] -- PROGRAM [ARGS...]` reads the secret through the same
query as `cred show --reveal` (no secret: not found, exit code 3) and starts PROGRAM directly,
never through a shell, with the secret in VAR (default `RUSTYMEM_SECRET`). `EnvVarName` accepts
`^[A-Za-z_][A-Za-z0-9_]{0,63}$`; anything else is an invalid value (exit code 5). The child shares
standard input, output, error and the rest of the environment. The command exits with the child's
code, 128 plus the signal when a signal ended it, or 1 with a clear message when the program
cannot start. The secret is never printed or logged. Trade-off: other processes of the same user
can read a running program's environment, so it is safer than a command line, not private.

When a secret is not found, or the keychain fails, and `CODEX_SANDBOX` is set, the message adds
that the keychain may be out of reach from this sandbox. The binary reads the variable once at
startup and hands it to the presentation layer; the domain never sees it.

`doctor` now stores, reads, compares and deletes a probe secret under the credential name
`rustymem-doctor-probe` (the current time in hex, never printed) and names the failed step. On
macOS it also runs `codesign -dvvv` on the running binary and prints `signature:` as a team, as
ad-hoc (a new build must move the secrets, decision 0009) or unknown. The `SecretVault::check`
method went away: a round trip replaces it.
