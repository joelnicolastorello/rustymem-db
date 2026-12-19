//! `cred handover`: runs the new build to store one secret as its own.

use std::path::Path;
use std::process::{Command, Stdio};

use rustymem_application::{AppError, SecretReceiver};
use rustymem_domain::{CredentialName, SecretValue};

use super::ChildPrograms;
use super::ssh::{KEPT, SYSTEM_PATH};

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
        child
            .arg("--db")
            .arg(scratch.path().join("handover.db"))
            .args(["cred", "add", name.as_str(), "--secret-stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        let mut running = child.spawn().map_err(|error| failed(error.to_string()))?;
        if let Some(mut input) = running.stdin.take() {
            std::io::Write::write_all(&mut input, secret.expose().as_bytes())
                .map_err(|error| failed(error.to_string()))?;
        }
        let status = running.wait().map_err(|error| failed(error.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(failed(format!("stopped with {status}")))
        }
    }
}
