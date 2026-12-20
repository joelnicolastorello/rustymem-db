//! `cred handover`: runs the new build to store one secret as its own.

use std::path::Path;
use std::process::{Command, Stdio};

use rustymem_application::{AppError, SecretReceiver, handover_receipt};
use rustymem_domain::{CredentialName, SecretValue};

use super::ChildPrograms;
use super::{KEPT, SYSTEM_PATH};

impl SecretReceiver for ChildPrograms {
    fn receive(
        &self,
        binary: &Path,
        name: &CredentialName,
        secret: &SecretValue,
    ) -> Result<(), AppError> {
        let failed = |detail: String| AppError::Program {
            program: binary.display().to_string(),
            detail,
        };
        // A throwaway database: the new build only touches the secret store, never our rows;
        // its errors (never a secret) reach our standard error.
        let scratch = tempfile::tempdir().map_err(|error| failed(error.to_string()))?;
        let mut child = Command::new(binary);
        child.env_clear().env("PATH", SYSTEM_PATH);
        for variable in KEPT {
            if let Some(value) = std::env::var_os(variable) {
                child.env(variable, value);
            }
        }
        // A development build under test keeps the receiver on the same stand-in keychain.
        #[cfg(debug_assertions)]
        if let Some(value) = std::env::var_os("RUSTYMEM_TEST_VAULT") {
            child.env("RUSTYMEM_TEST_VAULT", value);
        }
        // `cred receive` keeps the bytes as sent and confirms with one line that names the
        // credential and counts the bytes it read back; an exit code alone proves nothing.
        child
            .arg("--db")
            .arg(scratch.path().join("handover.db"))
            .args(["cred", "receive", name.as_str()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut running = child.spawn().map_err(|error| failed(error.to_string()))?;
        if let Some(mut input) = running.stdin.take() {
            std::io::Write::write_all(&mut input, secret.expose().as_bytes())
                .map_err(|error| failed(error.to_string()))?;
        }
        let output = running
            .wait_with_output()
            .map_err(|error| failed(error.to_string()))?;
        let expected = handover_receipt(name, secret.expose().len());
        if !output.status.success() {
            Err(failed(format!("stopped with {}", output.status)))
        } else if output.stdout != expected.as_bytes() {
            Err(failed("it did not confirm the secret it kept".to_owned()))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    // A stand-in for the new build: a shell script with the given body.
    fn receiver(dir: &Path, body: &str) -> std::path::PathBuf {
        let path = dir.join("receiver");
        std::fs::write(&path, format!("#!/bin/sh\ncat >/dev/null\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    fn give(binary: &Path) -> Result<(), AppError> {
        let name = CredentialName::new("box").unwrap();
        let secret = SecretValue::from_stored("key\n").unwrap();
        ChildPrograms.receive(binary, &name, &secret)
    }

    #[test]
    fn a_receiver_that_exits_0_without_confirming_has_not_taken_it() {
        let dir = tempfile::tempdir().unwrap();
        assert!(give(&receiver(dir.path(), "exit 0")).is_err());
        let wrong = receiver(dir.path(), "printf 'received box 3\\n'");
        assert!(give(&wrong).is_err(), "a cut line break is not the secret");
        let right = receiver(dir.path(), "printf 'received box 4\\n'");
        give(&right).unwrap();
    }
}
