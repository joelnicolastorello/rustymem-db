//! Reads a host's ssh keys with the system `ssh-keyscan`, and shows their fingerprints.

use std::process::{Command, Stdio};

use rustymem_application::{AppError, HostKeyScanner};
use rustymem_domain::{DomainError, Host, HostKeys, Port, host_key_bytes};
use sha2::{Digest, Sha256};

use super::{ChildPrograms, KEPT, SYSTEM_PATH};

/// The system `ssh-keyscan`.
const KEYSCAN: &str = "/usr/bin/ssh-keyscan";

impl HostKeyScanner for ChildPrograms {
    fn scan(&self, host: &Host, port: Option<Port>) -> Result<String, AppError> {
        let failed = |detail: String| AppError::Program {
            program: "ssh-keyscan".to_owned(),
            detail,
        };
        let mut command = Command::new(KEYSCAN);
        command.env_clear().env("PATH", SYSTEM_PATH);
        for name in KEPT {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.args(["-T", "10", "-p"]);
        command.arg(port.map_or(22, Port::get).to_string());
        command.args(["--", host.as_str()]);
        let output = command
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|error| failed(error.to_string()))?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        if text.trim().is_empty() {
            return Err(failed(format!("no keys from {}", host.as_str())));
        }
        Ok(text)
    }

    fn fingerprints(&self, keys: &HostKeys) -> Result<Vec<String>, AppError> {
        keys.keys()
            .iter()
            .map(|key| fingerprint(key).map_err(AppError::from))
            .collect()
    }
}

/// `TYPE SHA256:...` as `ssh-keygen -l` prints it; a key that is not well formed is an error.
fn fingerprint(key: &str) -> Result<String, DomainError> {
    let (kind, bytes) = host_key_bytes(key)?;
    Ok(format!(
        "{kind} SHA256:{}",
        encode_base64(&Sha256::digest(bytes))
    ))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

// Standard base64 without padding.
fn encode_base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let joined = chunk.iter().enumerate().fold(0_u32, |all, (at, byte)| {
            all | (u32::from(*byte) << (16 - 8 * at))
        });
        for index in 0..=chunk.len() {
            let six = (joined >> (18 - 6 * index)) & 0x3f;
            text.push(char::from(ALPHABET[six as usize]));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    // The key of 32 bytes 0 to 31, as `ssh-keygen` would write it.
    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f";

    #[test]
    fn base64_encodes_and_fingerprints_look_like_ssh_keygen() {
        assert_eq!(encode_base64(b"hello"), "aGVsbG8");
        assert_eq!(
            fingerprint(KEY).unwrap(),
            "ssh-ed25519 SHA256:ZkAslGjFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA"
        );
    }

    #[test]
    fn a_key_that_is_not_well_formed_has_no_fingerprint() {
        assert!(fingerprint("ssh-ed25519 YWJj").is_err());
        let stored = HostKeys::from_stored("ssh-ed25519 YWJj").unwrap();
        assert!(ChildPrograms.fingerprints(&stored).is_err());
        let good = HostKeys::parse(KEY).unwrap();
        assert_eq!(ChildPrograms.fingerprints(&good).unwrap().len(), 1);
    }
}
