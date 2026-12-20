//! The one way the end-to-end tests start `rustymem`: no inherited `RUSTYMEM_*` variable (an
//! agent socket, a database, a signing identity) reaches the child, so a test never writes
//! outside its own folder.

use std::process::Command;

/// A command for the binary with every inherited `RUSTYMEM_*` variable removed; the test sets
/// what it needs on top.
pub fn rustymem() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rustymem"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("RUSTYMEM_") {
            command.env_remove(name);
        }
    }
    command.env_remove("CODEX_SANDBOX");
    command
}
