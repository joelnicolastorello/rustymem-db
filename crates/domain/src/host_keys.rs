//! The ssh host keys a credential trusts, pinned once so `rustymem ssh` never accepts another.

use crate::error::{DomainError, Field, Reason};

const MAX_KEYS: usize = 8;
const MAX_KEY_CHARS: usize = 2048;

/// Key types ssh offers for a host.
const TYPES: [&str; 6] = [
    "ssh-ed25519",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "ssh-rsa",
    "sk-ssh-ed25519@openssh.com",
];

/// One to eight public host keys, each a line `TYPE BASE64` as `ssh-keyscan` prints it after
/// the host name; stored and compared as given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKeys(Vec<String>);

impl HostKeys {
    /// Parses keys one per line; blank lines and `#` comments are skipped, a host name in front
    /// of the type (as `ssh-keyscan` prints it) is dropped, and duplicates are kept once.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let mut keys: Vec<String> = Vec::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let key = key_of(line)?;
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        if keys.is_empty() {
            return Err(DomainError::new(Field::HostKeys, Reason::Empty));
        }
        if keys.len() > MAX_KEYS {
            return Err(DomainError::new(
                Field::HostKeys,
                Reason::TooMany { max: MAX_KEYS },
            ));
        }
        keys.sort();
        Ok(Self(keys))
    }

    /// The keys, one `TYPE BASE64` per line, sorted.
    #[must_use]
    pub fn as_text(&self) -> String {
        self.0.join("\n")
    }

    /// Each key as `TYPE BASE64`.
    #[must_use]
    pub fn keys(&self) -> &[String] {
        &self.0
    }
}

// The `TYPE BASE64` part of one line, checked.
fn key_of(line: &str) -> Result<String, DomainError> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let start = words
        .iter()
        .position(|word| TYPES.contains(word))
        .ok_or(DomainError::new(Field::HostKeys, Reason::Unknown))?;
    let body = words
        .get(start + 1)
        .ok_or(DomainError::new(Field::HostKeys, Reason::Empty))?;
    let base64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    if !body.chars().all(base64) {
        return Err(DomainError::new(Field::HostKeys, Reason::BadCharacter));
    }
    if body.len() > MAX_KEY_CHARS {
        return Err(DomainError::new(
            Field::HostKeys,
            Reason::TooLong { max: MAX_KEY_CHARS },
        ));
    }
    Ok(format!("{} {body}", words[start]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyscan_lines_become_sorted_keys_without_the_host() {
        let keys = HostKeys::parse(
            "# 10.0.0.5:22 SSH-2.0\n10.0.0.5 ssh-rsa AAAAB3Nza\n10.0.0.5 ssh-ed25519 AAAAC3Nz\n\nssh-ed25519 AAAAC3Nz",
        )
        .unwrap();
        assert_eq!(keys.as_text(), "ssh-ed25519 AAAAC3Nz\nssh-rsa AAAAB3Nza");
        assert_eq!(HostKeys::parse(&keys.as_text()).unwrap(), keys);
    }

    #[test]
    fn unknown_types_options_and_bad_characters_are_refused() {
        assert!(HostKeys::parse("").is_err());
        assert!(HostKeys::parse("host ssh-dss AAAA").is_err());
        assert!(HostKeys::parse("host ssh-ed25519 AA$A").is_err());
        assert!(HostKeys::parse("ssh-ed25519").is_err());
    }
}
