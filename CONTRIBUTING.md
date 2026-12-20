# Contributing

Thanks for helping. This page is the short way in; [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
has the details and [docs/decisions](docs/decisions) explains why things are the way they are.

## Before you start

- Open an issue first for anything bigger than a fix, so we agree on the shape before you write it.
- Security problems go through a private report, as [SECURITY.md](SECURITY.md) explains, never a
  public issue.
- Everything in the repository is in English: code, comments, docs and messages.

## Build and check

```bash
sh scripts/verify.sh
```

It runs every gate: rustfmt, clippy with the pedantic group, the architecture tests, all tests,
cargo-deny, cargo-audit, cargo-machete and the docs. A pull request is ready when it ends with
`9 passed, 0 failed, 0 skipped`. A skipped gate means a tool is missing; install it rather than
ignoring it. The toolchain is pinned in `rust-toolchain.toml`.

The tests never touch your real memory or your real keychain: each one uses a throwaway database,
and every command-line test runs with `RUSTYMEM_APPROVAL=none`, so no test ever opens a dialog,
and with `RUSTYMEM_TEST_VAULT` set to a temporary folder, where a debug build keeps its "keychain"
(one file per entry). Release builds ignore that variable. A new test that starts `rustymem`
must set it too.
The dialog adapters are tested with stand-in programs (`sh`, `osascript` and PowerShell scripts
that show nothing).

## The layers in five minutes

The workspace has one crate per layer, and dependencies only point inward. The architecture tests
in `crates/architecture-tests` fail the build if they don't.

| Crate | Put here |
| --- | --- |
| `crates/domain` | Values that can only exist valid (`MemoryName`, `CredentialName`, `CommandLine`...) and the rules that decide with them. No I/O, no dependencies. |
| `crates/application` | One use case per write, in its own file (`credentials/reveal.rs`); reads grouped in `queries.rs`. The ports (traits) the use cases need are in `ports.rs`. |
| `crates/infrastructure` | The adapters: SQLite, keychain, dialogs, files, child processes. |
| `crates/presentation` | The command line (clap), hooks, rendering and every text the user reads, in the `messages` module. |
| `crates/bootstrap` | The `rustymem` binary: builds the adapters and wires them to the commands. Nothing else. |

Follow one command to see the whole path. `rustymem cred show NAME --reveal`:

1. `presentation/src/cli.rs` parses it into `CredAction::Show`.
2. `presentation/src/commands/catalog.rs` builds the `RevealSecret` use case with the ports from
   `Services`.
3. `application/src/credentials/reveal.rs` checks the name, passes the `SecretGate` (approval and
   log) and reads the keychain through the `SecretVault` port.
4. `infrastructure/src/keychain.rs` implements `SecretVault`; `infrastructure/src/sqlite/` the
   storage ports.
5. Errors travel as `AppError`; `presentation/src/messages.rs` turns each one into a text and an
   exit code.

## Rules the gates check

- No `unwrap`, `expect` or `panic!` outside tests; errors are typed enums (`thiserror`).
- No `unsafe`.
- Files under 400 lines, functions under 50.
- One short comment per function or block saying what it does; no line-by-line comments.
- User-facing text only in `crates/presentation/src/messages.rs` and its submodules.
- Secrets never go to the database, logs, exports or output, except the one `--reveal` prints.

## Changing behavior

- Add a test for the new behavior and for the failure that matters.
- A schema change is a new file in `crates/infrastructure/src/sqlite/schema/`, added to
  `MIGRATIONS`; never edit a released one.
- A decision someone might later question gets a short file in `docs/decisions/`.
- Note the change under "Unreleased" in `CHANGELOG.md`.

## The post-commit hook is for the maintainer

`scripts/git-hooks/post-commit` pushes every commit straight to `origin`. It is off unless you run
`git config core.hooksPath scripts/git-hooks`. Contributors should not enable it: work on a branch
of your fork and open a pull request.
