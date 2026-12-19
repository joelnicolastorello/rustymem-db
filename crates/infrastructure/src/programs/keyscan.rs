//! Reads a host's ssh keys with the system `ssh-keyscan`, and shows their fingerprints.

use std::process::{Command, Stdio};

use rustymem_application::{AppError, HostKeyScanner};
use rustymem_domain::{Host, HostKeys, Port};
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

    fn fingerprints(&self, keys: &HostKeys) -> Vec<String> {
        keys.keys().iter().map(|key| fingerprint(key)).collect()
    }
}

/// `TYPE SHA256:...` as `ssh-keygen -l` prints it.
fn fingerprint(key: &str) -> String {
    let (kind, body) = key.split_once(' ').unwrap_or((key, ""));
    let digest =
        decode_base64(body).map_or_else(String::new, |bytes| encode_base64(&Sha256::digest(bytes)));
    format!("{kind} SHA256:{digest}")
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

// Standard base64, padding optional.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = 0_u32;
    let mut bits = 0;
    for symbol in text.trim_end_matches('=').bytes() {
        let value = ALPHABET.iter().position(|letter| *letter == symbol)?;
        buffer = (buffer << 6) | u32::try_from(value).ok()?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((buffer >> bits) & 0xff).ok()?);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_and_fingerprints_look_like_ssh_keygen() {
        assert_eq!(encode_base64(b"hello"), "aGVsbG8");
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        // `printf 'abc' | openssl dgst -sha256 -binary | base64` without padding.
        assert_eq!(
            fingerprint("ssh-ed25519 YWJj"),
            "ssh-ed25519 SHA256:ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0"
        );
    }
}
