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
    /// of the type (as `ssh-keyscan` prints it) is dropped, and duplicates are kept once. Each
    /// key must decode to the wire format of its declared type; a ninth distinct key is refused
    /// as soon as it appears.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        Self::collect(text, true)
    }

    /// Reads keys already stored, which an older version accepted with only the alphabet checked:
    /// a pin that no longer passes `parse` stays readable, and `host_key_bytes` refuses it.
    pub fn from_stored(text: &str) -> Result<Self, DomainError> {
        Self::collect(text, false)
    }

    // The keys of `text`, with their structure checked when `strict`.
    fn collect(text: &str, strict: bool) -> Result<Self, DomainError> {
        let mut keys: Vec<String> = Vec::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let key = key_of(line, strict)?;
            if keys.contains(&key) {
                continue;
            }
            if keys.len() == MAX_KEYS {
                return Err(DomainError::new(
                    Field::HostKeys,
                    Reason::TooMany { max: MAX_KEYS },
                ));
            }
            keys.push(key);
        }
        if keys.is_empty() {
            return Err(DomainError::new(Field::HostKeys, Reason::Empty));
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

/// The type and the decoded bytes of one `TYPE BASE64` key, after checking that they are the
/// wire format of that type.
pub fn host_key_bytes(key: &str) -> Result<(&str, Vec<u8>), DomainError> {
    let (kind, body) = key
        .split_once(' ')
        .ok_or(DomainError::new(Field::HostKeys, Reason::Empty))?;
    let bytes = decode_base64(body)?;
    if !matches_type(kind, &bytes) {
        return Err(DomainError::new(Field::HostKeys, Reason::Unknown));
    }
    Ok((kind, bytes))
}

// The `TYPE BASE64` part of one line, checked.
fn key_of(line: &str, strict: bool) -> Result<String, DomainError> {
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
    let key = format!("{} {body}", words[start]);
    if strict {
        host_key_bytes(&key)?;
    }
    Ok(key)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

// Standard base64; padding is optional but, when present, completes the last group.
fn decode_base64(text: &str) -> Result<Vec<u8>, DomainError> {
    let bad = DomainError::new(Field::HostKeys, Reason::BadCharacter);
    let digits = text.trim_end_matches('=');
    let padding = text.len() - digits.len();
    if digits.len() % 4 == 1 || (padding > 0 && !(digits.len() + padding).is_multiple_of(4)) {
        return Err(bad);
    }
    let mut bytes = Vec::new();
    let mut buffer = 0_u32;
    let mut bits = 0;
    for symbol in digits.bytes() {
        let value = ALPHABET
            .iter()
            .position(|letter| *letter == symbol)
            .ok_or(bad)?;
        buffer = (buffer << 6) | u32::try_from(value).map_err(|_| bad)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((buffer >> bits) & 0xff).map_err(|_| bad)?);
        }
    }
    Ok(bytes)
}

// Splits wire-format bytes into their length-prefixed strings; none when one is cut short or
// bytes remain that belong to no string.
fn wire_strings(mut bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let mut parts = Vec::new();
    while !bytes.is_empty() {
        let (length, rest) = bytes.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
        let (part, rest) = rest.split_at_checked(length)?;
        parts.push(part);
        bytes = rest;
    }
    Some(parts)
}

// Whether the bytes are the public key of the declared type: the first string names that type
// and the rest has the strings and lengths the type has.
fn matches_type(kind: &str, bytes: &[u8]) -> bool {
    let Some((name, rest)) = wire_strings(bytes).and_then(|parts| {
        let (name, rest) = parts.split_first()?;
        Some((name.to_vec(), rest.to_vec()))
    }) else {
        return false;
    };
    if name != kind.as_bytes() {
        return false;
    }
    match (kind, rest.as_slice()) {
        ("ssh-ed25519", [key]) => key.len() == 32,
        ("sk-ssh-ed25519@openssh.com", [key, application]) => {
            key.len() == 32 && !application.is_empty()
        }
        ("ssh-rsa", [exponent, modulus]) => {
            is_positive_integer(exponent) && is_positive_integer(modulus)
        }
        (_, [curve, point]) => kind.strip_prefix("ecdsa-sha2-").is_some_and(|name| {
            curve == &name.as_bytes() && ecdsa_point_size(name) == Some(point.len())
        }),
        _ => false,
    }
}

// An SSH `mpint` that is not empty and not negative.
fn is_positive_integer(number: &[u8]) -> bool {
    number.first().is_some_and(|first| first & 0x80 == 0)
}

// The length of an uncompressed point of a NIST curve: a 4 and both coordinates.
fn ecdsa_point_size(curve: &str) -> Option<usize> {
    match curve {
        "nistp256" => Some(65),
        "nistp384" => Some(97),
        "nistp521" => Some(133),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Standard base64 with padding, to build keys for the tests.
    fn base64(bytes: &[u8]) -> String {
        let mut text = String::new();
        for chunk in bytes.chunks(3) {
            let joined = chunk.iter().enumerate().fold(0_u32, |all, (at, byte)| {
                all | (u32::from(*byte) << (16 - 8 * at))
            });
            for index in 0..=chunk.len() {
                let six = usize::try_from((joined >> (18 - 6 * index)) & 0x3f).unwrap();
                text.push(char::from(ALPHABET[six]));
            }
            text.push_str(&"=".repeat(3 - chunk.len()));
        }
        text
    }

    // One length-prefixed wire string.
    fn string(bytes: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(bytes.len()).unwrap().to_be_bytes().to_vec();
        out.extend_from_slice(bytes);
        out
    }

    // A well-formed `TYPE BASE64` key of the type, with `seed` making the key bytes differ.
    fn key(kind: &str, seed: u8) -> String {
        let mut blob = string(kind.as_bytes());
        match kind {
            "ssh-ed25519" => blob.extend(string(&[seed; 32])),
            "sk-ssh-ed25519@openssh.com" => {
                blob.extend(string(&[seed; 32]));
                blob.extend(string(b"ssh:"));
            }
            "ssh-rsa" => {
                blob.extend(string(&[1, 0, 1]));
                blob.extend(string(&[seed | 1; 129]));
            }
            _ => {
                let curve = kind.trim_start_matches("ecdsa-sha2-");
                blob.extend(string(curve.as_bytes()));
                let mut point = vec![seed; ecdsa_point_size(curve).unwrap()];
                point[0] = 4;
                blob.extend(string(&point));
            }
        }
        format!("{kind} {}", base64(&blob))
    }

    #[test]
    fn keyscan_lines_become_sorted_keys_without_the_host() {
        let rsa = key("ssh-rsa", 4);
        let ed = key("ssh-ed25519", 7);
        let keys = HostKeys::parse(&format!(
            "# 10.0.0.5:22 SSH-2.0\n10.0.0.5 {rsa}\n10.0.0.5 {ed}\n\n{ed}"
        ))
        .unwrap();
        assert_eq!(keys.as_text(), format!("{ed}\n{rsa}"));
        assert_eq!(HostKeys::parse(&keys.as_text()).unwrap(), keys);
    }

    #[test]
    fn every_key_type_ssh_offers_is_accepted_when_well_formed() {
        for kind in TYPES {
            let line = key(kind, 9);
            let (found, bytes) = host_key_bytes(&line).unwrap();
            assert_eq!(found, kind);
            assert!(bytes.len() > 20);
            assert!(HostKeys::parse(&line).is_ok(), "{kind}");
        }
    }

    #[test]
    fn unknown_types_options_and_bad_characters_are_refused() {
        assert!(HostKeys::parse("").is_err());
        assert!(HostKeys::parse("host ssh-dss AAAA").is_err());
        assert!(HostKeys::parse("host ssh-ed25519 AA$A").is_err());
        assert!(HostKeys::parse("ssh-ed25519").is_err());
    }

    #[test]
    fn a_key_that_is_not_the_wire_format_of_its_type_is_refused() {
        let ed = key("ssh-ed25519", 1);
        let (_, good) = host_key_bytes(&ed).unwrap();
        let body = |bytes: &[u8]| format!("ssh-ed25519 {}", base64(bytes));
        // Only the alphabet was right: the old reader kept all of these.
        assert!(HostKeys::parse("ssh-ed25519 AAAAC3Nz").is_err());
        assert!(HostKeys::parse("ssh-ed25519 YWJj").is_err());
        // A cut key, a key with bytes left over and a key of the wrong length.
        assert!(HostKeys::parse(&body(&good[..good.len() - 1])).is_err());
        assert!(HostKeys::parse(&body(&[good.clone(), vec![0]].concat())).is_err());
        let mut short = string(b"ssh-ed25519");
        short.extend(string(&[1; 31]));
        assert!(HostKeys::parse(&body(&short)).is_err());
        // The declared type differs from the one inside the key.
        let rsa_inside = key("ssh-rsa", 2).replace("ssh-rsa", "ssh-ed25519");
        assert!(HostKeys::parse(&rsa_inside).is_err());
        let ecdsa = key("ecdsa-sha2-nistp256", 3).replace("nistp256", "nistp384");
        assert!(HostKeys::parse(&ecdsa).is_err());
        // Bad padding.
        assert!(HostKeys::parse(&format!("{ed}=")).is_err());
        assert!(HostKeys::parse(&format!("{}=", ed.trim_end_matches('='))).is_err());
    }

    #[test]
    fn the_ninth_distinct_key_is_refused_and_repeats_do_not_count() {
        let lines: Vec<String> = (0..9).map(|seed| key("ssh-ed25519", seed)).collect();
        assert!(HostKeys::parse(&lines[..8].join("\n")).is_ok());
        let repeated = format!("{}\n{}", lines[..8].join("\n"), lines[3]);
        assert_eq!(HostKeys::parse(&repeated).unwrap().keys().len(), 8);
        let refused = HostKeys::parse(&lines.join("\n"));
        assert_eq!(
            refused,
            Err(DomainError::new(
                Field::HostKeys,
                Reason::TooMany { max: MAX_KEYS }
            ))
        );
        // The ninth is refused before a later line, even a bad one, is looked at.
        let later_bad = format!("{}\nnot a key", lines.join("\n"));
        assert_eq!(HostKeys::parse(&later_bad), refused);
    }

    #[test]
    fn a_stored_pin_an_older_version_accepted_stays_readable_but_has_no_bytes() {
        let stored = HostKeys::from_stored("ssh-ed25519 AAAAC3Nz").unwrap();
        assert_eq!(stored.as_text(), "ssh-ed25519 AAAAC3Nz");
        assert!(host_key_bytes(&stored.keys()[0]).is_err());
    }
}
