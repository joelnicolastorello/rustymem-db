//! `cred handover`: runs the new build to store one secret as its own.

use std::path::Path;
use std::process::{Command, Stdio};

use rustymem_application::{AppError, BuildId, EntryAddress, SecretReceiver, handover_receipt};
use rustymem_domain::{CredentialName, SecretValue};
use sha2::{Digest, Sha256};

use super::ChildPrograms;
use super::{KEPT, SYSTEM_PATH};
use crate::private_files::private_temp_dir;

impl SecretReceiver for ChildPrograms {
    // The SHA-256 of the binary's file, so a later run knows which build holds a version.
    fn identify(&self, binary: &Path) -> Result<BuildId, AppError> {
        let bytes = std::fs::read(binary).map_err(|error| AppError::Program {
            program: binary.display().to_string(),
            detail: error.to_string(),
        })?;
        BuildId::new(&crate::integrity::hex(&Sha256::digest(&bytes)))
    }

    fn receive(
        &self,
        binary: &Path,
        name: &CredentialName,
        at: Option<&EntryAddress>,
        secret: &SecretValue,
    ) -> Result<(), AppError> {
        let failed = |detail: String| AppError::Program {
            program: binary.display().to_string(),
            detail,
        };
        if at.is_none() && secret.expose().ends_with(['\n', '\r']) {
            return Err(failed(
                "an older build would drop its final line break".to_owned(),
            ));
        }
        // A throwaway database: the new build only touches the secret store, never our rows;
        // its errors (never a secret) reach our standard error.
        let scratch = private_temp_dir("rustymem-handover-", None)
            .map_err(|error| failed(error.to_string()))?;
        let mut child = receiver_command(binary, &scratch.path().join(OLD_SCRATCH), name, at);
        child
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
        } else if at.is_some() && output.stdout != expected.as_bytes() {
            Err(failed("it did not confirm the secret it kept".to_owned()))
        } else {
            Ok(())
        }
    }
}

// The receiving build's command line, with a minimal environment. `cred receive` keeps the bytes
// as sent in the entry the sender reserved and confirms with one line that names the credential
// and counts the bytes it read back. A build of 0.8 (the way back, `--shared`) only knows
// `cred add`, which drops a final line break and confirms nothing.
fn receiver_command(
    binary: &Path,
    database: &Path,
    name: &CredentialName,
    at: Option<&EntryAddress>,
) -> Command {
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
    child.arg("--db").arg(database);
    if let Some(at) = at {
        child
            .args(["cred", "receive", name.as_str(), "--namespace"])
            .arg(&at.namespace)
            .arg("--version")
            .arg(at.version.to_string());
    } else {
        child.args(["cred", "add", name.as_str(), "--secret-stdin"]);
    }
    child
}

/// The file name of the throwaway database a handover gives the receiving build; rustymem 0.8
/// uses the same one, which is how a newer build recognizes an old sender.
const OLD_SCRATCH: &str = "handover.db";

/// Whether this run is the receiving side of a handover from rustymem 0.8, which runs
/// `cred add NAME --secret-stdin` on a new throwaway database after deleting its own entry:
/// the secret must then go to the shared service, never to that database's own namespace.
#[must_use]
pub fn is_old_handover_scratch(database: &Path, existed: bool) -> bool {
    !existed && database.file_name().is_some_and(|name| name == OLD_SCRATCH)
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
        let at = EntryAddress::parse("0123456789abcdef0123456789abcdef", 2).unwrap();
        ChildPrograms.receive(binary, &name, Some(&at), &secret)
    }

    #[test]
    fn an_older_build_is_never_given_a_secret_it_would_change() {
        let dir = tempfile::tempdir().unwrap();
        let name = CredentialName::new("box").unwrap();
        let ends = SecretValue::from_stored("key\n").unwrap();
        let fine = SecretValue::from_stored("key").unwrap();
        let old = receiver(dir.path(), "exit 0");
        assert!(ChildPrograms.receive(&old, &name, None, &ends).is_err());
        ChildPrograms.receive(&old, &name, None, &fine).unwrap();
        let failing = receiver(dir.path(), "exit 1");
        assert!(ChildPrograms.receive(&failing, &name, None, &fine).is_err());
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
