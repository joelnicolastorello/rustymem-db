# 0020 `cred exec` hides the secret from the program's output and refuses shells

`cred exec` gives a secret to a program the caller names. If that program is a shell or prints its
environment (`sh -c 'echo $X'`, `printenv`), the secret ends up in the output that the assistant
reads. Three measures keep it out, none of them a sandbox:

- **Refused programs.** The program, and the one `sshpass` starts, may not be a shell, an
  interpreter, a program that prints its environment or input (`env`, `printenv`, `echo`, `cat`,
  `ps`, `jq`), a wrapper that runs another program (`sudo`, `timeout`, `xargs`, `find`) or a
  debugger. Names are compared without folders, `.exe` or version suffixes, in lowercase. The
  refusal comes before the gate and the keychain (exit code 6).
- **Masked output.** The program's standard output and error pass through rustymem, which
  replaces every appearance of the secret with `********`, also when it arrives split across
  reads. Secrets shorter than four characters are not masked, which would garble the output.
- **`--stdin`.** The secret and a newline go to the program's standard input instead of a
  variable, for `sudo -S` and similar. This replaces the recipes that piped the secret through
  `sh -c 'printf ...'`, which the first rule now refuses. HTTP tokens use curl's own variables:
  `curl --variable %TOKEN --expand-header 'Authorization: Bearer {{TOKEN}}' URL`.

What it does not stop: an allowed program told to leak the secret in a changed form (psql's
`\!`, an ssh `ProxyCommand`, a request to a server that echoes headers). The mask catches the
secret as it is, not reversed or encoded. The approval, which shows the whole command, and
`cred log` cover that case.

Because the output is piped, an interactive program sees a pipe, not a terminal, on its output;
standard input stays the terminal unless `--stdin` is used.
